//! What the task views show, worked out from tasks and boards. Pure: no UI, no disk, no clock
//! (callers pass today and now).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eco_tasks::{order_between, reference_name, Board, Date, Priority, Task, TaskId};

/// The key of the personal vault's scope; a project's key is its folder.
pub const PERSONAL: &str = "personal";
/// The column of the tasks whose status no column has. Not a status.
pub const OTHER: &str = "__otras";
/// A claim without activity for this long looks abandoned.
pub const STALE_MINUTES: i64 = 120;

/// Where tasks live: the personal vault or one project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub key: String,
    pub name: String,
    /// The project folder; `None` for the personal vault.
    pub project: Option<PathBuf>,
    /// The folder new tasks go to.
    pub dir: PathBuf,
}

/// A task and what needs the rest of its folder to be known.
#[derive(Debug, Clone)]
pub struct Item {
    pub scope: String,
    pub task: Task,
    pub blocked: bool,
    /// Checkboxes of the description: done and total.
    pub progress: Option<(usize, usize)>,
}

impl Item {
    pub fn new(scope: impl Into<String>, task: Task) -> Self {
        let subtasks = eco_notes::tasks_in(&task.body);
        let done = subtasks.iter().filter(|t| t.done).count();
        Self {
            scope: scope.into(),
            progress: (!subtasks.is_empty()).then_some((done, subtasks.len())),
            blocked: false,
            task,
        }
    }

    pub fn dir(&self) -> &Path {
        self.task.path.parent().unwrap_or_else(|| Path::new(""))
    }
}

pub fn is_done(status: &str) -> bool {
    status.trim().eq_ignore_ascii_case("done")
}

pub fn in_review(status: &str) -> bool {
    status.trim().eq_ignore_ascii_case("review")
}

/// Marks who is blocked, by the rule of `eco_tasks`: a blocker stops blocking only when it is a
/// task of the same folder, found by id or title, that is done.
pub fn mark_blocked(items: &mut [Item]) {
    let mut done: HashMap<(PathBuf, String), bool> = HashMap::new();
    for item in items.iter() {
        let dir = item.dir().to_path_buf();
        let finished = is_done(&item.task.status);
        done.insert((dir.clone(), item.task.title.to_lowercase()), finished);
        done.insert((dir, item.task.id.as_str().to_string()), finished);
    }
    for item in items.iter_mut() {
        let dir = item.dir().to_path_buf();
        item.blocked = item.task.blocked_by.iter().any(|r| {
            !done
                .get(&(dir.clone(), reference_name(r)))
                .copied()
                .unwrap_or(false)
        });
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub text: String,
    pub tag: Option<String>,
    pub priority: Option<Priority>,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.tag.is_none() && self.priority.is_none()
    }

    pub fn matches(&self, task: &Task) -> bool {
        let words = self.text.to_lowercase();
        let text = || {
            let all = format!("{}\n{}\n{}", task.title, task.tags.join(" "), task.body);
            all.to_lowercase()
        };
        let tag = self
            .tag
            .as_ref()
            .is_none_or(|t| task.tags.iter().any(|o| o.eq_ignore_ascii_case(t)));
        let priority = self.priority.is_none_or(|p| task.priority == Some(p));
        tag && priority
            && (words.trim().is_empty() || {
                let text = text();
                words.split_whitespace().all(|w| text.contains(w))
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnView {
    pub id: String,
    pub title: String,
    /// Indexes into the items, in display order.
    pub cards: Vec<usize>,
}

pub fn by_order(items: &[Item], cards: &mut [usize]) {
    cards.sort_by(|&a, &b| {
        let (a, b) = (&items[a].task, &items[b].task);
        a.order
            .total_cmp(&b.order)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
}

/// The columns of `board` for the tasks of `scope` that pass both filters. "Otras" is only there
/// when some task has a status without a column.
pub fn columns(items: &[Item], scope: &str, board: &Board, filter: &Filter) -> Vec<ColumnView> {
    let mut out: Vec<ColumnView> = board
        .columns
        .iter()
        .map(|c| ColumnView {
            id: c.id.clone(),
            title: c.title.clone(),
            cards: Vec::new(),
        })
        .collect();
    let mut other = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if item.scope != scope || !board.filter.matches(&item.task) || !filter.matches(&item.task) {
            continue;
        }
        let status = item.task.status.trim();
        match out.iter_mut().find(|c| c.id.eq_ignore_ascii_case(status)) {
            Some(column) => column.cards.push(index),
            None => other.push(index),
        }
    }
    if !other.is_empty() {
        out.push(ColumnView {
            id: OTHER.into(),
            title: "Otras".into(),
            cards: other,
        });
    }
    for column in &mut out {
        by_order(items, &mut column.cards);
    }
    out
}

/// The `order` changes that put `moved` between `before` and `after`. `column` is the whole
/// destination column in order, without `moved`. Usually one change; when the neighbours leave no
/// room (equal or missing orders), the column is numbered again.
pub fn plan_move(
    column: &[(TaskId, f64)],
    moved: (&TaskId, f64),
    before: Option<&TaskId>,
    after: Option<&TaskId>,
) -> Vec<(TaskId, f64)> {
    let at = |id: Option<&TaskId>| id.and_then(|id| column.iter().position(|c| &c.0 == id));
    let index = match (at(after), at(before)) {
        (Some(after), _) => after,
        (None, Some(before)) => before + 1,
        (None, None) => column.len(),
    };
    let above = index.checked_sub(1).map(|i| column[i].1);
    let below = column.get(index).map(|c| c.1);
    let order = order_between(above, below);
    let fits = above.is_none_or(|a| a < order) && below.is_none_or(|b| order < b);
    if fits {
        return if order == moved.1 {
            Vec::new()
        } else {
            vec![(moved.0.clone(), order)]
        };
    }
    let mut all: Vec<(TaskId, f64)> = column.to_vec();
    all.insert(index, (moved.0.clone(), moved.1));
    all.into_iter()
        .enumerate()
        .filter_map(|(i, (id, old))| {
            let new = (i + 1) as f64 * 1000.0;
            (new != old).then_some((id, new))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    Overdue,
    Today,
    Week,
    Later,
    None,
}

impl Due {
    pub const ALL: [Self; 5] = [
        Self::Overdue,
        Self::Today,
        Self::Week,
        Self::Later,
        Self::None,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Overdue => "Vencidas",
            Self::Today => "Hoy",
            Self::Week => "Semana",
            Self::Later => "Más adelante",
            Self::None => "Sin fecha",
        }
    }
}

/// Days since 1970-01-01.
pub fn day_number(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// The date of a [`day_number`].
pub fn date_of(number: i64) -> Date {
    let z = number + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    Date {
        year: (yoe + era * 400 + i64::from(month <= 2)) as u16,
        month: month as u8,
        day: (doy - (153 * mp + 2) / 5 + 1) as u8,
    }
}

pub fn days(date: Date) -> i64 {
    day_number(date.year.into(), date.month.into(), date.day.into())
}

pub fn due_group(due: Option<Date>, today: Date) -> Due {
    let Some(due) = due else {
        return Due::None;
    };
    match days(due) - days(today) {
        ..0 => Due::Overdue,
        0 => Due::Today,
        1..=7 => Due::Week,
        _ => Due::Later,
    }
}

const MONTHS: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
];

/// "Hoy", "Mañana", "Ayer" or "3 ene" (with the year when it is another one).
pub fn date_label(date: Date, today: Date) -> String {
    match days(date) - days(today) {
        0 => "Hoy".into(),
        1 => "Mañana".into(),
        -1 => "Ayer".into(),
        _ => {
            let month = MONTHS[usize::from(date.month.clamp(1, 12)) - 1];
            if date.year == today.year {
                format!("{} {month}", date.day)
            } else {
                format!("{} {month} {}", date.day, date.year)
            }
        }
    }
}

/// Open tasks of every scope that pass the filter, grouped by date; empty groups are left out.
pub fn mine(items: &[Item], filter: &Filter, today: Date) -> Vec<(Due, Vec<usize>)> {
    Due::ALL
        .into_iter()
        .filter_map(|group| {
            let mut found: Vec<usize> = (0..items.len())
                .filter(|&i| {
                    let task = &items[i].task;
                    !is_done(&task.status)
                        && due_group(task.due, today) == group
                        && filter.matches(task)
                })
                .collect();
            by_order(items, &mut found);
            found.sort_by_key(|&i| (items[i].task.due.map(days), priority_rank(&items[i].task)));
            (!found.is_empty()).then_some((group, found))
        })
        .collect()
}

fn priority_rank(task: &Task) -> u8 {
    match task.priority {
        Some(Priority::Urgent) => 0,
        Some(Priority::High) => 1,
        Some(Priority::Medium) => 2,
        Some(Priority::Low) => 3,
        None => 4,
    }
}

pub fn priority_label(priority: Option<Priority>) -> &'static str {
    match priority {
        Some(Priority::Urgent) => "Urgente",
        Some(Priority::High) => "Alta",
        Some(Priority::Medium) => "Media",
        Some(Priority::Low) => "Baja",
        None => "Sin prioridad",
    }
}

/// Minutes since 1970 of `2026-12-24T10:32…` or `2026-12-24 10:32`.
pub fn minutes_of(stamp: &str) -> Option<i64> {
    let date = Date::parse(stamp.get(..10)?)?;
    let hour: i64 = stamp.get(11..13)?.parse().ok()?;
    let minute: i64 = stamp.get(14..16)?.parse().ok()?;
    Some(days(date) * 1440 + hour * 60 + minute)
}

/// Minutes since the last thing a claimed task's agent did: the claim or a newer log line.
pub fn idle_minutes(task: &Task, now: &str) -> Option<i64> {
    let claimed = minutes_of(task.claimed.as_deref()?)?;
    let logged = task.log.iter().filter_map(|e| minutes_of(&e.when)).max();
    Some(minutes_of(now)? - logged.map_or(claimed, |l| l.max(claimed)))
}

pub fn is_stale(task: &Task, now: &str) -> bool {
    idle_minutes(task, now).is_some_and(|m| m >= STALE_MINUTES)
}

/// "hace 5 min", "hace 3 h", "hace 2 días".
pub fn ago(minutes: i64) -> String {
    match minutes {
        ..1 => "hace un momento".into(),
        1..60 => format!("hace {minutes} min"),
        60..2880 => format!("hace {} h", minutes / 60),
        _ => format!("hace {} días", minutes / 1440),
    }
}

/// An id for a new column called `title`, not in `taken`.
pub fn column_id(title: &str, taken: &[String]) -> String {
    let mut slug = String::new();
    for c in title.to_lowercase().chars() {
        let c = match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            'ñ' => 'n',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug: String = slug.trim_end_matches('-').chars().take(30).collect();
    let base = if slug.is_empty() {
        "columna".to_string()
    } else {
        slug
    };
    (1..)
        .map(|n| match n {
            1 => base.clone(),
            n => format!("{base}-{n}"),
        })
        .find(|id| !taken.iter().any(|t| t.eq_ignore_ascii_case(id)))
        .unwrap_or(base)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use eco_tasks::Column;

    pub(crate) fn task(n: u32, title: &str, status: &str, order: f64) -> Task {
        let raw = format!("---\ntype: task\nid: t-{n:06}\nstatus: {status}\norder: {order}\n---\n");
        eco_tasks::parse_task(Path::new(&format!("d/{title}.md")), &raw)
            .unwrap()
            .unwrap()
    }

    fn item(n: u32, title: &str, status: &str, order: f64) -> Item {
        Item::new(PERSONAL, task(n, title, status, order))
    }

    fn day(text: &str) -> Date {
        Date::parse(text).unwrap()
    }

    #[test]
    fn unknown_statuses_go_to_otras_and_cards_follow_order() {
        let items = [
            item(1, "b", "todo", 2000.0),
            item(2, "a", "todo", 1000.0),
            item(3, "c", "waiting", 1.0),
            item(4, "d", "DONE", 1.0),
        ];
        let board = Board::default();
        let cols = columns(&items, PERSONAL, &board, &Filter::default());
        let ids: Vec<&str> = cols.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["todo", "in-progress", "review", "done", OTHER]);
        assert_eq!(cols[0].cards, [1, 0]);
        assert_eq!(cols[3].cards, [3]);
        assert_eq!(cols[4].cards, [2]);
        let none = columns(&items[..2], PERSONAL, &board, &Filter::default());
        assert_eq!(none.len(), 4, "no Otras without strays");
        assert!(columns(&items, "p", &board, &Filter::default())
            .iter()
            .all(|c| c.cards.is_empty()));
        let custom = Board {
            columns: vec![Column {
                id: "waiting".into(),
                title: "Espera".into(),
            }],
            ..Board::default()
        };
        let cols = columns(&items, PERSONAL, &custom, &Filter::default());
        assert_eq!(cols[0].cards, [2]);
        assert_eq!(cols[1].cards.len(), 3);
    }

    #[test]
    fn filters_by_words_tag_and_priority() {
        let mut t = task(1, "Arreglar el login", "todo", 1.0);
        t.tags = vec!["API".into()];
        t.priority = Some(Priority::High);
        t.body = "falla con correo".into();
        let ok = |text: &str, tag: Option<&str>, priority| {
            Filter {
                text: text.into(),
                tag: tag.map(Into::into),
                priority,
            }
            .matches(&t)
        };
        assert!(ok("login correo", Some("api"), Some(Priority::High)));
        assert!(!ok("login nada", None, None));
        assert!(!ok("", Some("ui"), None));
        assert!(!ok("", None, Some(Priority::Low)));
    }

    #[test]
    fn blocked_until_the_blocker_in_the_same_folder_is_done() {
        let mut items = [item(1, "Base", "todo", 1.0), item(2, "Encima", "todo", 2.0)];
        items[1].task.blocked_by = vec!["[[Base]]".into()];
        mark_blocked(&mut items);
        assert!(items[1].blocked && !items[0].blocked);
        items[0].task.status = "done".into();
        mark_blocked(&mut items);
        assert!(!items[1].blocked);
        items[1].task.blocked_by = vec!["[[No existe]]".into()];
        mark_blocked(&mut items);
        assert!(items[1].blocked);
    }

    #[test]
    fn a_move_changes_one_order_or_renumbers_when_there_is_no_room() {
        let id = |n: u32| TaskId::parse(&format!("t-{n:06}")).unwrap();
        let column = [(id(1), 1000.0), (id(2), 2000.0)];
        let moved = id(9);
        let go = |b: Option<u32>, a: Option<u32>| {
            plan_move(
                &column,
                (&moved, 5.0),
                b.map(id).as_ref(),
                a.map(id).as_ref(),
            )
        };
        assert_eq!(go(Some(1), Some(2)), [(id(9), 1500.0)]);
        assert_eq!(go(None, Some(1)), [(id(9), 0.0)]);
        assert_eq!(go(Some(2), None), [(id(9), 3000.0)]);
        assert_eq!(go(None, None), [(id(9), 3000.0)]);
        let flat = [(id(1), 0.0), (id(2), 0.0)];
        assert_eq!(
            plan_move(&flat, (&moved, 0.0), Some(&id(1)), Some(&id(2))),
            [(id(1), 1000.0), (id(9), 2000.0), (id(2), 3000.0)]
        );
    }

    #[test]
    fn mine_groups_open_tasks_by_date() {
        let today = day("2026-12-24");
        let mut items: Vec<Item> = (1..=6)
            .map(|n| item(n, &format!("t{n}"), "todo", f64::from(n)))
            .collect();
        for (i, due) in ["2026-12-23", "2026-12-24", "2026-12-31", "2027-01-01"]
            .iter()
            .enumerate()
        {
            items[i].task.due = Some(day(due));
        }
        items[5].task.status = "done".into();
        let groups: Vec<(&str, Vec<usize>)> = mine(&items, &Filter::default(), today)
            .into_iter()
            .map(|(d, i)| (d.label(), i))
            .collect();
        assert_eq!(
            groups,
            [
                ("Vencidas", vec![0]),
                ("Hoy", vec![1]),
                ("Semana", vec![2]),
                ("Más adelante", vec![3]),
                ("Sin fecha", vec![4]),
            ]
        );
        assert_eq!(date_label(day("2026-12-25"), today), "Mañana");
        assert_eq!(date_label(day("2027-01-03"), today), "3 ene 2027");
        assert_eq!(date_of(days(today) + 8), day("2027-01-01"));
    }

    #[test]
    fn a_claim_goes_stale_after_two_hours_without_a_log_line() {
        let mut t = task(1, "a", "in-progress", 1.0);
        assert!(!is_stale(&t, "2026-12-24T12:00:00Z"));
        t.claimed = Some("2026-12-24T09:00:00Z".into());
        assert!(is_stale(&t, "2026-12-24T11:00:00Z"));
        assert!(!is_stale(&t, "2026-12-24T10:59:00Z"));
        t.log.push(eco_tasks::LogEntry {
            when: "2026-12-24 10:30".into(),
            actor: "claude".into(),
            text: "sigo".into(),
        });
        assert_eq!(idle_minutes(&t, "2026-12-24T11:00:00Z"), Some(30));
        assert_eq!(ago(180), "hace 3 h");
    }

    #[test]
    fn column_ids_are_ascii_and_unique() {
        assert_eq!(column_id("En pruebas (QA)", &[]), "en-pruebas-qa");
        assert_eq!(column_id("Revisión", &["revision".into()]), "revision-2");
        assert_eq!(column_id("***", &[]), "columna");
    }
}
