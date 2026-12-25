//! What of a selection becomes tasks, and which tasks wait for which. Pure: the rules about the
//! tasks themselves are `eco_tasks`'.

use std::collections::{HashMap, HashSet};

use eco_canvas::{Element, ElementId, Head, Kind, Scene};

use super::link;
use crate::plans::split::plain;

/// One task a selected element proposes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// The shape or the free text, never a bound text.
    pub element: ElementId,
    pub title: String,
    pub body: String,
    /// A ticked list item.
    pub done: bool,
    /// One of several items of one text.
    pub listed: bool,
    /// The link the element has now.
    pub link: Option<String>,
}

/// The item after a list mark, and whether it is ticked; `None` for a line that is no list item.
fn list_item(line: &str) -> Option<(&str, bool)> {
    let line = line.trim();
    let marked = ["- ", "* ", "+ "]
        .iter()
        .find_map(|m| line.strip_prefix(m))
        .or_else(|| {
            let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let rest = &line[digits..];
            (digits > 0)
                .then(|| rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")))
                .flatten()
        });
    let rest = marked.unwrap_or(line).trim_start();
    let boxed = [("[ ]", false), ("[]", false), ("[x]", true), ("[X]", true)]
        .iter()
        .find_map(|(mark, done)| Some((rest.strip_prefix(mark)?.trim_start(), *done)));
    boxed.or_else(|| marked.map(|_| (rest, false)))
}

/// `(title, body, ticked)` of each task a text proposes.
fn tasks_of(text: &str) -> Vec<(String, String, bool)> {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let items: Option<Vec<(&str, bool)>> = lines.iter().map(|l| list_item(l)).collect();
    if let Some(items) = items {
        return items
            .into_iter()
            .map(|(item, done)| (plain(item), String::new(), done))
            .filter(|t| !t.0.is_empty())
            .collect();
    }
    let mut rest = text.trim().splitn(2, '\n');
    let title = plain(rest.next().unwrap_or_default());
    let body = rest.next().unwrap_or_default().trim().replace('\r', "");
    if title.is_empty() {
        return Vec::new();
    }
    vec![(title, body, false)]
}

fn shape(kind: &Kind) -> bool {
    matches!(kind, Kind::Rectangle | Kind::Diamond | Kind::Ellipse)
}

/// What the element says, when it is one that can be a task.
fn said<'a>(scene: &'a Scene, element: &'a Element) -> Option<&'a str> {
    fn words(element: &Element) -> Option<&str> {
        match &element.kind {
            Kind::Text(t) if t.original.is_empty() => Some(&t.text),
            Kind::Text(t) => Some(&t.original),
            _ => None,
        }
    }
    if link::is_card(element) {
        None
    } else if shape(&element.kind) {
        element
            .bound
            .iter()
            .find_map(|b| words(scene.get(&b.id)?.as_ref()))
    } else {
        words(element)
    }
}

/// The tasks the selection proposes, in reading order.
pub fn pieces(scene: &Scene, selection: &[ElementId]) -> Vec<Piece> {
    let mut seen = HashSet::new();
    let mut holders: Vec<&Element> = selection
        .iter()
        .filter_map(|id| link::holder(scene, id))
        .filter(|e| seen.insert(e.id.clone()))
        .collect();
    holders.sort_by(|a, b| {
        (a.rect.y, a.rect.x)
            .partial_cmp(&(b.rect.y, b.rect.x))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut out = Vec::new();
    for element in holders {
        let Some(text) = said(scene, element) else {
            continue;
        };
        let tasks = tasks_of(text);
        let listed = tasks.len() > 1;
        out.extend(tasks.into_iter().map(|(title, body, done)| Piece {
            element: element.id.clone(),
            title,
            body,
            done,
            listed,
            link: element.link.clone(),
        }));
    }
    out
}

/// `(blocker, blocked)` of every arrow of the board between two elements: an arrow from A to B
/// says B waits for A.
pub fn arrows(scene: &Scene) -> Vec<(ElementId, ElementId)> {
    let held = |id: &ElementId| link::holder(scene, id).map(|e| e.id.clone());
    let mut seen = HashSet::new();
    scene
        .elements()
        .iter()
        .filter_map(|e| {
            let Kind::Arrow(line) = &e.kind else {
                return None;
            };
            let start = held(&line.start.as_ref()?.element)?;
            let end = held(&line.end.as_ref()?.element)?;
            let (at_start, at_end) = (line.start_head != Head::None, line.end_head != Head::None);
            match (at_start, at_end) {
                // Both ways says nothing about who goes first.
                (true, true) => None,
                (true, false) => Some((end, start)),
                _ => Some((start, end)),
            }
        })
        .filter(|(a, b)| a != b && seen.insert((a.clone(), b.clone())))
        .collect()
}

/// For each edge, whether it is part of a loop of these edges.
pub fn in_cycle(edges: &[(usize, usize)]) -> Vec<bool> {
    let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
    for &(from, to) in edges {
        next.entry(from).or_default().push(to);
    }
    let reaches = |from: usize, goal: usize| {
        let (mut seen, mut stack) = (HashSet::new(), vec![from]);
        while let Some(at) = stack.pop() {
            if at == goal {
                return true;
            }
            if seen.insert(at) {
                stack.extend(next.get(&at).into_iter().flatten());
            }
        }
        false
    };
    edges.iter().map(|&(from, to)| reaches(to, from)).collect()
}

#[cfg(test)]
mod tests;
