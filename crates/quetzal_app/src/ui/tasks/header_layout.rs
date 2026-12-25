//! How the header of the task views fits a width: what keeps its label, and when it takes two
//! rows. Pure, so the widths are tested.

/// The widest a scope's name gets before it is cut.
pub const SCOPE_CHARS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeaderLayout {
    pub two_rows: bool,
    /// "Tareas". The sidebar already names the place when there is no room.
    pub title: bool,
    /// Width of the search field; `None` takes what is left of its row.
    pub search: Option<f32>,
    /// "Agrupar" is an icon.
    pub group_icon: bool,
    /// "Filtros" is an icon and its count.
    pub filters_icon: bool,
}

/// `width` is the header's, padding included; `scope_chars` the length of the scope's name.
pub fn header_layout(width: f32, scope_chars: usize) -> HeaderLayout {
    // What a name longer than "Personal" adds.
    let extra = 7.5 * scope_chars.min(SCOPE_CHARS).saturating_sub(8) as f32;
    let one_row = |search, group_icon, filters_icon| HeaderLayout {
        two_rows: false,
        title: true,
        search: Some(search),
        group_icon,
        filters_icon,
    };
    if width >= 1030.0 + extra {
        one_row(180.0, false, false)
    } else if width >= 875.0 + extra {
        one_row(140.0, true, false)
    } else if width >= 800.0 + extra {
        one_row(120.0, true, true)
    } else {
        HeaderLayout {
            two_rows: true,
            title: width >= 400.0 + extra,
            search: None,
            group_icon: true,
            filters_icon: true,
        }
    }
}

/// The name of the scope as its button shows it.
pub fn scope_label(name: &str) -> String {
    if name.chars().count() <= SCOPE_CHARS {
        return name.to_string();
    }
    let cut: String = name.chars().take(SCOPE_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The content column of a window with the sidebar open and floating panels.
    fn column(window: f32) -> f32 {
        window - crate::ui::SIDEBAR_W - 8.0
    }

    #[test]
    fn one_row_at_1125_and_two_in_a_narrow_window() {
        let at = |window| header_layout(column(window), 8);
        assert!(!at(1125.0).two_rows && at(1125.0).title);
        assert!(!at(1400.0).two_rows && !at(1400.0).group_icon);
        assert!(at(900.0).two_rows);
        assert!(at(654.0).two_rows && at(654.0).title);
        assert!(!header_layout(column(640.0), 16).title);
        // With the sidebar hidden the same window has room again.
        assert!(!header_layout(900.0, 8).two_rows);
    }

    #[test]
    fn a_long_scope_name_is_cut_and_takes_room() {
        assert_eq!(scope_label("Personal"), "Personal");
        let long = scope_label("un proyecto de nombre muy largo");
        assert!(long.chars().count() <= SCOPE_CHARS && long.ends_with('…'));
        assert!(header_layout(900.0, 16).filters_icon);
        assert!(!header_layout(900.0, 8).filters_icon);
    }
}
