//! Live styling of the Markdown source: which bytes look like what. The text stays as written;
//! the segments are disjoint and sorted. Pure.

use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag};

/// Longer notes stay unstyled so that typing stays instant.
pub const MAX_STYLED: usize = 200_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Text,
    Heading,
    /// Markup symbols.
    Dim,
    Link,
    Tag,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tint {
    #[default]
    None,
    Code,
    Tag,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Style {
    pub tone: Tone,
    pub tint: Tint,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
}

/// What a range of the source is; overlapping layers merge into one [`Style`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layer {
    Bold,
    Italic,
    Strike,
    Heading,
    Link,
    Tag,
    Code,
    Dim,
}

const LAYERS: usize = 8;

#[derive(Default)]
struct Painter<'a> {
    text: &'a str,
    layers: Vec<(Range<usize>, Layer)>,
    /// Where a `#` is not a tag.
    masked: Vec<Range<usize>>,
}

impl Painter<'_> {
    fn add(&mut self, range: Range<usize>, layer: Layer) {
        if range.start < range.end {
            self.layers.push((range, layer));
        }
    }

    /// `head` bytes at the start and `tail` at the end are markup.
    fn wrapped(&mut self, range: Range<usize>, head: usize, tail: usize) {
        if head + tail <= range.len() {
            self.add(range.start..range.start + head, Layer::Dim);
            self.add(range.end - tail..range.end, Layer::Dim);
        }
    }

    fn heading(&mut self, range: Range<usize>) {
        let source = self.text[range.clone()].trim_end();
        let range = range.start..range.start + source.len();
        self.add(range.clone(), Layer::Heading);
        self.add(range.clone(), Layer::Bold);
        let hashes = source.len() - source.trim_start_matches('#').len();
        if hashes == 0 {
            // Setext: the underline is the markup.
            if let Some(at) = source.rfind('\n') {
                self.add(range.start + at + 1..range.end, Layer::Dim);
            }
            return;
        }
        let rest = &source[hashes..];
        let space = rest.len() - rest.trim_start().len();
        self.add(range.start..range.start + hashes + space, Layer::Dim);
        let open = rest.trim_end_matches('#');
        if open.len() < rest.len() && open.ends_with(' ') {
            self.add(range.start + hashes + open.len()..range.end, Layer::Dim);
        }
    }

    fn code_block(&mut self, range: Range<usize>) {
        let source = self.text[range.clone()].trim_end();
        let range = range.start..range.start + source.len();
        self.add(range.clone(), Layer::Code);
        self.masked.push(range.clone());
        let fence = |line: &str| {
            let line = line.trim_start_matches([' ', '>', '\t']);
            line.starts_with("```") || line.starts_with("~~~")
        };
        let first = source.split('\n').next().unwrap_or("");
        if !fence(first) {
            return;
        }
        self.add(range.start..range.start + first.len(), Layer::Dim);
        if let Some(at) = source.rfind('\n') {
            if fence(&source[at + 1..]) {
                self.add(range.start + at + 1..range.end, Layer::Dim);
            }
        }
    }

    fn link(&mut self, kind: LinkType, range: Range<usize>, image: bool) {
        self.masked.push(range.clone());
        let source = &self.text[range.clone()];
        let head = usize::from(image);
        let (open, close) = match kind {
            LinkType::WikiLink { .. } => {
                let alias = source.find('|').map(|at| at + 1);
                (alias.unwrap_or(head + 2), 2)
            }
            LinkType::Autolink | LinkType::Email => (1, 1),
            _ => {
                let mid = source.rfind("](").or_else(|| source.rfind("]["));
                let tail = mid.map_or(1, |at| source.len() - at);
                (head + 1, tail)
            }
        };
        if open + close <= source.len() {
            self.add(range.start + open..range.end - close, Layer::Link);
            self.wrapped(range, open, close);
        }
    }

    /// The bullet or number that opens a list item.
    fn item(&mut self, start: usize) {
        let rest = &self.text[start..];
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let len = match rest[digits..].chars().next() {
            Some('.' | ')') if digits > 0 => digits + 1,
            Some('-' | '*' | '+') if digits == 0 => 1,
            _ => return,
        };
        self.add(start..start + len, Layer::Dim);
    }

    fn quote(&mut self, range: Range<usize>) {
        // The range starts at the first `>`; later lines keep their indentation.
        let mut at = range.start;
        for line in self.text[range].split_inclusive('\n') {
            let marks = line.len() - line.trim_start_matches([' ', '\t', '>']).len();
            let lead = line.len() - line.trim_start_matches([' ', '\t']).len();
            if line[lead..].starts_with('>') {
                self.add(at + lead..at + marks, Layer::Dim);
            }
            at += line.len();
        }
    }

    fn tags(&mut self) {
        self.masked.sort_by_key(|r| r.start);
        let mut masked = self.masked.iter().peekable();
        let mut previous = ' ';
        let mut found = Vec::new();
        for (i, c) in self.text.char_indices() {
            while masked.next_if(|r| r.end <= i).is_some() {}
            let inside = masked.peek().is_some_and(|r| r.start <= i);
            if c == '#' && !inside && (previous.is_whitespace() || previous == '(') {
                let rest = &self.text[i + 1..];
                let len = rest.find(|c| !is_tag_char(c)).unwrap_or(rest.len());
                if rest[..len].chars().any(|c| !c.is_ascii_digit()) {
                    found.push(i..i + 1 + len);
                }
            }
            previous = c;
        }
        for range in found {
            self.add(range, Layer::Tag);
        }
    }

    /// The layers as disjoint sorted segments.
    fn flatten(self) -> Vec<(Range<usize>, Style)> {
        let mut edges: Vec<(usize, usize, bool)> = self
            .layers
            .iter()
            .flat_map(|(r, l)| [(r.start, *l as usize, true), (r.end, *l as usize, false)])
            .collect();
        edges.sort_unstable();
        let mut open = [0usize; LAYERS];
        let mut out: Vec<(Range<usize>, Style)> = Vec::new();
        let mut from = 0;
        for (at, layer, starts) in edges {
            let style = style_of(&open);
            if at > from && style != Style::default() {
                match out.last_mut() {
                    Some((r, s)) if r.end == from && *s == style => r.end = at,
                    _ => out.push((from..at, style)),
                }
            }
            from = at;
            if starts {
                open[layer] += 1;
            } else {
                open[layer] -= 1;
            }
        }
        out
    }
}

fn style_of(open: &[usize; LAYERS]) -> Style {
    let on = |layer: Layer| open[layer as usize] > 0;
    let tone = if on(Layer::Dim) {
        Tone::Dim
    } else if on(Layer::Tag) {
        Tone::Tag
    } else if on(Layer::Link) {
        Tone::Link
    } else if on(Layer::Heading) {
        Tone::Heading
    } else {
        Tone::Text
    };
    let tint = if on(Layer::Code) {
        Tint::Code
    } else if on(Layer::Tag) {
        Tint::Tag
    } else {
        Tint::None
    };
    Style {
        tone,
        tint,
        bold: on(Layer::Bold),
        italic: on(Layer::Italic),
        strike: on(Layer::Strike),
    }
}

pub fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

pub fn spans(text: &str) -> Vec<(Range<usize>, Style)> {
    if text.len() > MAX_STYLED {
        return Vec::new();
    }
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_WIKILINKS;
    let mut p = Painter {
        text,
        ..Painter::default()
    };
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { .. }) => p.heading(range),
            Event::Start(Tag::Strong) => {
                p.add(range.clone(), Layer::Bold);
                p.wrapped(range, 2, 2);
            }
            Event::Start(Tag::Emphasis) => {
                p.add(range.clone(), Layer::Italic);
                p.wrapped(range, 1, 1);
            }
            Event::Start(Tag::Strikethrough) => {
                let tildes = text[range.clone()]
                    .bytes()
                    .take_while(|&b| b == b'~')
                    .count();
                p.add(range.clone(), Layer::Strike);
                p.wrapped(range, tildes, tildes);
            }
            Event::Code(_) => {
                let ticks = text[range.clone()]
                    .bytes()
                    .take_while(|&b| b == b'`')
                    .count();
                p.add(range.clone(), Layer::Code);
                p.masked.push(range.clone());
                p.wrapped(range, ticks, ticks);
            }
            Event::Start(Tag::CodeBlock(_)) => p.code_block(range),
            Event::Start(Tag::Link { link_type, .. }) => p.link(link_type, range, false),
            Event::Start(Tag::Image { link_type, .. }) => p.link(link_type, range, true),
            Event::Start(Tag::Item) => p.item(range.start),
            Event::Start(Tag::BlockQuote(_)) => p.quote(range),
            Event::TaskListMarker(_) | Event::Rule => {
                let len = text[range.clone()].trim_end().len();
                p.add(range.start..range.start + len, Layer::Dim);
            }
            Event::Html(_) | Event::InlineHtml(_) => p.masked.push(range),
            _ => {}
        }
    }
    p.tags();
    p.flatten()
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
