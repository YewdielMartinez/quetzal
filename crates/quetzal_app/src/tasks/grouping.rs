//! Board columns by the board's "Agrupar por", and what dropping a card in one changes. Only
//! grouping by status touches `status` and `order`; every other grouping changes its own property
//! through the same patch the open task uses. Pure.

use eco_tasks::{reference_name, Board, GroupBy, NewTask, Priority, Task, TaskPatch, Tone};

use super::model::{self, priority_label, Filter, Item, OTHER};

/// The column of the tasks without a value for the grouped property.
pub const NONE: &str = "__sin";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnView {
    pub id: String,
    pub title: String,
    /// What a task dropped here gets: a status, a priority word, a plan link or a tag.
    pub value: Option<String>,
    pub tone: Tone,
    /// Indexes into the items, in display order.
    pub cards: Vec<usize>,
}

impl ColumnView {
    fn new(id: impl Into<String>, title: impl Into<String>, value: Option<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            value,
            tone: Tone::Neutral,
            cards: Vec::new(),
        }
    }
}

/// The usual colour of a status; the board may choose another.
pub fn status_tone(board: &Board, status: &str) -> Tone {
    if let Some(tone) = board.view.colors.get(status) {
        return *tone;
    }
    match status {
        "in-progress" => Tone::Info,
        "review" => Tone::Warning,
        "done" => Tone::Success,
        _ => Tone::Neutral,
    }
}

/// The tags that are columns: the chosen ones, else every tag of the scope's tasks.
pub fn tag_columns(items: &[Item], scope: &str, board: &Board) -> Vec<String> {
    if !board.view.tag_columns.is_empty() {
        return board.view.tag_columns.clone();
    }
    let mut tags: Vec<String> = items
        .iter()
        .filter(|i| i.scope == scope)
        .flat_map(|i| i.task.tags.iter().cloned())
        .collect();
    tags.sort_by_key(|t| t.to_lowercase());
    tags.dedup_by_key(|t| t.to_lowercase());
    tags
}

fn has(task: &Task, tag: &str) -> bool {
    task.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
}

fn plan_title(link: &str) -> String {
    let inner = link.trim().trim_start_matches("[[").trim_end_matches("]]");
    let name = inner.split('|').next().unwrap_or(inner);
    name.rsplit('/').next().unwrap_or(name).to_string()
}

fn priority_id(priority: Priority) -> String {
    format!("priority:{}", priority.as_str())
}

fn plan_id(link: &str) -> String {
    format!("plan:{}", reference_name(link))
}

fn tag_id(tag: &str) -> String {
    format!("tag:{}", tag.to_lowercase())
}

/// The columns of `board` for the tasks of `scope` that pass both filters. `plans` are the titles
/// of the plans that exist.
pub fn columns(
    items: &[Item],
    scope: &str,
    board: &Board,
    filter: &Filter,
    plans: &[String],
) -> Vec<ColumnView> {
    let shown = |item: &Item| {
        item.scope == scope && board.filter.matches(&item.task) && filter.matches(&item.task)
    };
    let group = board.view.group_by;
    if group == GroupBy::Status {
        return model::columns(items, scope, board, filter)
            .into_iter()
            .map(|c| {
                let value = (c.id != OTHER).then(|| c.id.clone());
                let tone = status_tone(board, &c.id);
                ColumnView {
                    tone,
                    cards: c.cards,
                    ..ColumnView::new(c.id, c.title, value)
                }
            })
            .collect();
    }
    let tags = tag_columns(items, scope, board);
    let mut out: Vec<ColumnView> = match group {
        GroupBy::Priority => [
            (Priority::Urgent, Tone::Error),
            (Priority::High, Tone::Warning),
            (Priority::Medium, Tone::Info),
            (Priority::Low, Tone::Neutral),
        ]
        .into_iter()
        .map(|(p, tone)| ColumnView {
            tone,
            ..ColumnView::new(
                priority_id(p),
                priority_label(Some(p)),
                Some(p.as_str().into()),
            )
        })
        .collect(),
        GroupBy::Plan => {
            let mut links: Vec<String> = plans.iter().map(|p| format!("[[{p}]]")).collect();
            // A task may name a plan that is not there; it keeps a column.
            links.extend(
                items
                    .iter()
                    .filter(|i| i.scope == scope)
                    .filter_map(|i| i.task.plan.clone()),
            );
            let mut out: Vec<ColumnView> = Vec::new();
            for link in links {
                let id = plan_id(&link);
                if !out.iter().any(|c| c.id == id) {
                    out.push(ColumnView::new(id, plan_title(&link), Some(link)));
                }
            }
            out
        }
        _ => tags
            .iter()
            .map(|t| ColumnView::new(tag_id(t), format!("#{t}"), Some(t.clone())))
            .collect(),
    };
    let none = match group {
        GroupBy::Priority => "Sin prioridad",
        GroupBy::Plan => "Sin plan",
        _ if board.view.tag_columns.is_empty() => "Sin etiqueta",
        _ => "Sin estas etiquetas",
    };
    out.push(ColumnView::new(NONE, none, None));
    for (index, item) in items.iter().enumerate() {
        if !shown(item) {
            continue;
        }
        let id = column_of(group, &item.task, &tags);
        let at = out.iter().position(|c| c.id == id);
        if let Some(at) = at.or_else(|| out.len().checked_sub(1)) {
            out[at].cards.push(index);
        }
    }
    for column in &mut out {
        model::by_order(items, &mut column.cards);
    }
    out
}

/// The column a task is in, for the groupings that are not by status.
pub fn column_of(group: GroupBy, task: &Task, tags: &[String]) -> String {
    let id = match group {
        GroupBy::Status => Some(task.status.clone()),
        GroupBy::Priority => task.priority.map(priority_id),
        GroupBy::Plan => task.plan.as_deref().map(plan_id),
        GroupBy::Tag => tags.iter().find(|t| has(task, t)).map(|t| tag_id(t)),
    };
    id.unwrap_or_else(|| NONE.into())
}

/// What dropping `task` in the column holding `value` changes, when not grouping by status.
/// `None` when nothing does. With tags, only the one that put the card where it was is swapped.
pub fn patch_for(
    group: GroupBy,
    task: &Task,
    value: Option<&str>,
    tags: &[String],
) -> Option<TaskPatch> {
    let mut patch = TaskPatch::default();
    match group {
        GroupBy::Status => return None,
        GroupBy::Priority => {
            let priority = value.and_then(Priority::parse);
            if priority == task.priority {
                return None;
            }
            patch.priority = Some(priority);
        }
        GroupBy::Plan => {
            if value.map(plan_id) == task.plan.as_deref().map(plan_id) {
                return None;
            }
            patch.plan = Some(value.map(String::from));
        }
        GroupBy::Tag => {
            let current = tags.iter().find(|t| has(task, t));
            if value.map(str::to_lowercase) == current.map(|t| t.to_lowercase()) {
                return None;
            }
            let mut next: Vec<String> = task
                .tags
                .iter()
                .filter(|t| !current.is_some_and(|c| c.eq_ignore_ascii_case(t)))
                .cloned()
                .collect();
            if let Some(tag) = value {
                if !next.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
                    next.push(tag.to_string());
                }
            }
            patch.tags = Some(next);
        }
    }
    Some(patch)
}

/// Gives a task created at the foot of a column what that column stands for.
pub fn new_in(group: GroupBy, value: Option<&str>, new: &mut NewTask) {
    let Some(value) = value else {
        return;
    };
    match group {
        GroupBy::Status => new.status = Some(value.into()),
        GroupBy::Priority => new.priority = Priority::parse(value),
        GroupBy::Plan => new.plan = Some(value.into()),
        GroupBy::Tag => {
            if !new.tags.iter().any(|t| t.eq_ignore_ascii_case(value)) {
                new.tags.push(value.into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::model::tests::task;
    use crate::tasks::model::PERSONAL;

    fn board(group_by: GroupBy, tags: &[&str]) -> Board {
        let mut board = Board::default();
        board.view.group_by = group_by;
        board.view.tag_columns = tags.iter().map(|t| t.to_string()).collect();
        board
    }

    fn items() -> Vec<Item> {
        let mut a = task(1, "a", "todo", 2.0);
        a.priority = Some(Priority::High);
        a.plan = Some("[[Planes/Uno]]".into());
        a.tags = vec!["web".into(), "api".into(), "x".into()];
        let b = task(2, "b", "raro", 1.0);
        vec![Item::new(PERSONAL, a), Item::new(PERSONAL, b)]
    }

    fn shape(items: &[Item], board: &Board) -> Vec<(String, Vec<usize>)> {
        columns(items, PERSONAL, board, &Filter::default(), &["Uno".into()])
            .into_iter()
            .map(|c| (c.title, c.cards))
            .collect()
    }

    #[test]
    fn each_grouping_has_its_columns_and_one_for_no_value() {
        let items = items();
        let by_priority = shape(&items, &board(GroupBy::Priority, &[]));
        assert_eq!(by_priority.len(), 5);
        assert_eq!(by_priority[1], ("Alta".into(), vec![0]));
        assert_eq!(by_priority[4], ("Sin prioridad".into(), vec![1]));
        assert_eq!(
            shape(&items, &board(GroupBy::Plan, &[])),
            [("Uno".into(), vec![0]), ("Sin plan".into(), vec![1])]
        );
        // The first column that matches takes the card.
        assert_eq!(
            shape(&items, &board(GroupBy::Tag, &["API", "web"])),
            [
                ("#API".into(), vec![0]),
                ("#web".into(), vec![]),
                ("Sin estas etiquetas".into(), vec![1]),
            ]
        );
        assert_eq!(shape(&items, &board(GroupBy::Tag, &[])).len(), 4);
    }

    #[test]
    fn a_move_changes_only_the_grouped_property() {
        let items = items();
        let t = &items[0].task;
        let tags: Vec<String> = vec!["api".into(), "ui".into()];
        let go = |g, v| patch_for(g, t, v, &tags);
        let p = go(GroupBy::Priority, Some("low")).unwrap();
        assert_eq!(p.priority, Some(Some(Priority::Low)));
        assert!(p.status.is_none() && p.order.is_none() && p.tags.is_none());
        assert_eq!(go(GroupBy::Priority, None).unwrap().priority, Some(None));
        assert!(go(GroupBy::Priority, Some("high")).is_none());
        assert_eq!(go(GroupBy::Plan, None).unwrap().plan, Some(None));
        assert!(go(GroupBy::Plan, Some("[[Uno]]")).is_none());
        assert_eq!(
            go(GroupBy::Tag, Some("ui")).unwrap().tags.unwrap(),
            ["web", "x", "ui"]
        );
        assert_eq!(go(GroupBy::Tag, None).unwrap().tags.unwrap(), ["web", "x"]);
        assert!(go(GroupBy::Tag, Some("API")).is_none());
        assert!(go(GroupBy::Status, Some("done")).is_none());
    }

    #[test]
    fn a_new_task_takes_the_value_of_its_column() {
        let mut new = NewTask::default();
        new_in(GroupBy::Priority, Some("urgent"), &mut new);
        new_in(GroupBy::Tag, Some("web"), &mut new);
        new_in(GroupBy::Plan, None, &mut new);
        assert_eq!(new.priority, Some(Priority::Urgent));
        assert_eq!(new.tags, ["web"]);
        assert!(new.plan.is_none() && new.status.is_none());
    }
}
