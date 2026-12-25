//! Markdown to a flat list of blocks for the preview. Pure.

use pulldown_cmark::{CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// `[[target]]` or a relative Markdown link.
    Note(String),
    /// `dronte://`, `selachi://` or `quetzal://`.
    App(String),
    Web(String),
}

impl Link {
    /// The scheme `QuetzalApp::follow_link` reads.
    pub fn url(&self) -> String {
        match self {
            Self::Note(target) => format!("note:{target}"),
            Self::App(uri) => format!("app:{uri}"),
            Self::Web(uri) => format!("web:{uri}"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: Option<Link>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph,
    Heading(u8),
    Code,
    Rule,
    Row {
        header: bool,
    },
    /// `![[target]]` or `![[target|400]]`; its spans are the link, shown when it is not a board.
    Embed {
        target: String,
        width: Option<u32>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    /// List nesting.
    pub depth: usize,
    /// `•`, `1.`, `☐` or `☑` on the first block of a list item.
    pub marker: Option<String>,
    pub quote: bool,
    pub spans: Vec<Span>,
    /// Cells of a table row.
    pub cells: Vec<Vec<Span>>,
}

pub fn link_of(kind: LinkType, url: &str) -> Link {
    let lower = url.to_ascii_lowercase();
    if matches!(kind, LinkType::WikiLink { .. }) {
        Link::Note(url.to_string())
    } else if ["dronte://", "selachi://", "quetzal://"]
        .iter()
        .any(|s| lower.starts_with(s))
    {
        Link::App(url.to_string())
    } else if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
    {
        Link::Web(url.to_string())
    } else {
        Link::Note(url.replace("%20", " "))
    }
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    spans: Vec<Span>,
    cells: Vec<Vec<Span>>,
    lists: Vec<Option<u64>>,
    marker: Option<String>,
    quote: usize,
    bold: usize,
    italic: usize,
    strike: usize,
    link: Option<Link>,
    /// The `![[…]]` being read: its target and where its spans start.
    embed: Option<(String, usize)>,
    /// In a heading or a table, where an embed stays a link.
    inline: bool,
}

/// What may be a board: no extension, or `.excalidraw`.
fn may_be_board(target: &str) -> bool {
    let name = target.rsplit('/').next().unwrap_or(target);
    name.rsplit_once('.').is_none_or(|(_, ext)| {
        ext.eq_ignore_ascii_case("excalidraw") || ext.contains(' ') || ext.len() > 10
    })
}

impl Builder {
    /// Turns the spans of an embed just read into a block of their own.
    fn end_embed(&mut self) {
        let Some((target, start)) = self.embed.take() else {
            return;
        };
        if self.inline || start > self.spans.len() {
            return;
        }
        let alias: String = self.spans[start..]
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        let width = alias.trim().parse::<u32>().ok().filter(|w| *w > 0);
        let link = self.link.clone();
        self.spans.truncate(start);
        // What was written before it, on lines of its own.
        if self.spans.iter().all(|s| s.text.trim().is_empty()) {
            self.spans.clear();
        }
        self.block(BlockKind::Paragraph);
        self.spans.push(Span {
            text: target.clone(),
            bold: false,
            italic: false,
            code: false,
            strike: false,
            link,
        });
        self.block(BlockKind::Embed { target, width });
    }

    fn text(&mut self, text: &str, code: bool) {
        self.spans.push(Span {
            text: text.to_string(),
            bold: self.bold > 0,
            italic: self.italic > 0,
            code,
            strike: self.strike > 0,
            link: self.link.clone(),
        });
    }

    fn block(&mut self, kind: BlockKind) {
        let spans = std::mem::take(&mut self.spans);
        let cells = std::mem::take(&mut self.cells);
        let marker = self.marker.take();
        if spans.is_empty()
            && cells.is_empty()
            && marker.is_none()
            && matches!(kind, BlockKind::Paragraph)
        {
            return;
        }
        self.blocks.push(Block {
            kind,
            depth: self.lists.len(),
            marker,
            quote: self.quote > 0,
            spans,
            cells,
        });
    }
}

pub fn parse(source: &str) -> Vec<Block> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_WIKILINKS;
    let mut b = Builder::default();
    for event in Parser::new_ext(source, options) {
        match event {
            Event::Start(tag) => match tag {
                Tag::List(start) => {
                    // Text of a tight item that has a nested list.
                    b.block(BlockKind::Paragraph);
                    b.lists.push(start);
                }
                Tag::Item => {
                    b.marker = Some(match b.lists.last_mut() {
                        Some(Some(n)) => {
                            let marker = format!("{n}.");
                            *n += 1;
                            marker
                        }
                        _ => "•".into(),
                    });
                }
                Tag::BlockQuote(_) => b.quote += 1,
                Tag::CodeBlock(CodeBlockKind::Fenced(_) | CodeBlockKind::Indented) => {}
                Tag::Strong => b.bold += 1,
                Tag::Emphasis => b.italic += 1,
                Tag::Strikethrough => b.strike += 1,
                Tag::Link {
                    link_type,
                    dest_url,
                    ..
                } => b.link = Some(link_of(link_type, &dest_url)),
                Tag::Image {
                    link_type,
                    dest_url,
                    ..
                } => {
                    let wiki = matches!(link_type, LinkType::WikiLink { .. });
                    if wiki && may_be_board(&dest_url) {
                        b.embed = Some((dest_url.to_string(), b.spans.len()));
                    }
                    b.link = Some(link_of(link_type, &dest_url));
                }
                Tag::Heading { .. } | Tag::Table(_) => b.inline = true,
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => b.block(BlockKind::Paragraph),
                TagEnd::Item => b.block(BlockKind::Paragraph),
                TagEnd::Heading(level) => {
                    b.inline = false;
                    b.block(BlockKind::Heading(level as u8));
                }
                TagEnd::Table => b.inline = false,
                TagEnd::CodeBlock => {
                    let text: String = b.spans.drain(..).map(|s| s.text).collect();
                    b.text(text.strip_suffix('\n').unwrap_or(&text), false);
                    b.block(BlockKind::Code);
                }
                TagEnd::List(_) => {
                    b.lists.pop();
                }
                TagEnd::BlockQuote(_) => b.quote = b.quote.saturating_sub(1),
                TagEnd::Strong => b.bold = b.bold.saturating_sub(1),
                TagEnd::Emphasis => b.italic = b.italic.saturating_sub(1),
                TagEnd::Strikethrough => b.strike = b.strike.saturating_sub(1),
                TagEnd::Link => b.link = None,
                TagEnd::Image => {
                    b.end_embed();
                    b.link = None;
                }
                TagEnd::TableCell => {
                    let cell = std::mem::take(&mut b.spans);
                    b.cells.push(cell);
                }
                TagEnd::TableHead => b.block(BlockKind::Row { header: true }),
                TagEnd::TableRow => b.block(BlockKind::Row { header: false }),
                _ => {}
            },
            Event::Text(text) => b.text(&text, false),
            Event::Code(text) => b.text(&text, true),
            Event::Html(text) | Event::InlineHtml(text) => b.text(&text, false),
            // Obsidian shows single line breaks.
            Event::SoftBreak | Event::HardBreak => b.text("\n", false),
            Event::Rule => b.block(BlockKind::Rule),
            Event::TaskListMarker(done) => {
                b.marker = Some(if done { "☑" } else { "☐" }.into());
            }
            _ => {}
        }
    }
    b.block(BlockKind::Paragraph);
    b.blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(block: &Block) -> String {
        block.spans.iter().map(|s| s.text.as_str()).collect()
    }

    fn links(blocks: &[Block]) -> Vec<Link> {
        blocks
            .iter()
            .flat_map(|b| &b.spans)
            .filter_map(|s| s.link.clone())
            .collect()
    }

    #[test]
    fn wiki_web_app_and_relative_links() {
        let blocks = parse(
            "[[Alpha]] [[dir/Beta|b]] [w](https://x.y) [t](dronte://c/d/t) [r](My%20note.md) `[[no]]`",
        );
        assert_eq!(
            links(&blocks),
            [
                Link::Note("Alpha".into()),
                Link::Note("dir/Beta".into()),
                Link::Web("https://x.y".into()),
                Link::App("dronte://c/d/t".into()),
                Link::Note("My note.md".into()),
            ]
        );
        assert!(text(&blocks[0]).starts_with("Alpha b w"));
    }

    #[test]
    fn embeds_are_blocks_of_their_own_with_their_width() {
        let blocks = parse("antes ![[Mapa|400]] después\n\n![[a/b.excalidraw]]\n\n![[foto.png]]");
        let embed = |target: &str, width| BlockKind::Embed {
            target: target.into(),
            width,
        };
        assert_eq!(text(&blocks[0]), "antes ");
        assert_eq!(blocks[1].kind, embed("Mapa", Some(400)));
        assert_eq!(links(&blocks[1..2]), [Link::Note("Mapa".into())]);
        assert_eq!(text(&blocks[2]), " después");
        assert_eq!(blocks[3].kind, embed("a/b.excalidraw", None));
        // Another kind of file stays a link, and so does one in a heading.
        assert_eq!(blocks[4].kind, BlockKind::Paragraph);
        let blocks = parse("# ![[Mapa]]\n\n|a|\n|-|\n|![[Mapa]]|");
        assert!(blocks
            .iter()
            .all(|b| !matches!(b.kind, BlockKind::Embed { .. })));
    }

    #[test]
    fn blocks_lists_tasks_tables_and_code() {
        let blocks = parse("# T\n\n- a\n  - b\n- [x] c\n\n```\nx = 1\n```\n\n|h|\n|-|\n|v|\n\n> q");
        assert_eq!(blocks[0].kind, BlockKind::Heading(1));
        assert_eq!((blocks[1].depth, text(&blocks[1])), (1, "a".into()));
        assert_eq!((blocks[2].depth, text(&blocks[2])), (2, "b".into()));
        assert_eq!(blocks[3].marker.as_deref(), Some("☑"));
        assert_eq!(blocks[4].kind, BlockKind::Code);
        assert_eq!(text(&blocks[4]), "x = 1");
        assert_eq!(blocks[5].kind, BlockKind::Row { header: true });
        assert_eq!(blocks[6].cells.len(), 1);
        assert!(blocks[7].quote);
    }
}
