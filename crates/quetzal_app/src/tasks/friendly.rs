//! How stored values read on screen. The files keep what they have.

use eco_tasks::Date;

use super::model::{date_label, days};

/// "Hoy 13:55", "Ayer 09:00", "22 dic 15:35" for a local date and time.
pub fn time_label(date: Date, hour: u8, minute: u8, today: Date) -> String {
    let day = if days(date) == days(today) - 1 {
        "Ayer".into()
    } else {
        date_label(date, today)
    };
    format!("{day} {hour:02}:{minute:02}")
}

/// A log line's `2026-12-24 13:55` (UTC) in local time; anything else as written.
pub fn log_time(stamp: &str, today: Date) -> String {
    let parsed = (|| {
        let date = Date::parse(stamp.get(..10)?)?;
        let hour: u8 = stamp.get(11..13)?.parse().ok()?;
        let minute: u8 = stamp.get(14..16)?.parse().ok()?;
        Some(to_local(date, hour, minute))
    })();
    parsed.map_or_else(
        || stamp.to_string(),
        |(date, hour, minute)| time_label(date, hour, minute, today),
    )
}

#[cfg(windows)]
fn to_local(date: Date, hour: u8, minute: u8) -> (Date, u8, u8) {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        millis: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SystemTimeToTzSpecificLocalTime(
            zone: *const std::ffi::c_void,
            utc: *const SystemTime,
            local: *mut SystemTime,
        ) -> i32;
    }
    let utc = SystemTime {
        year: date.year,
        month: date.month.into(),
        day: date.day.into(),
        hour: hour.into(),
        minute: minute.into(),
        ..SystemTime::default()
    };
    let mut local = SystemTime::default();
    // SAFETY: both structs have the layout of SYSTEMTIME and a null zone means the current one.
    let ok = unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) };
    if ok == 0 {
        return (date, hour, minute);
    }
    let date = Date {
        year: local.year,
        month: local.month as u8,
        day: local.day as u8,
    };
    (date, local.hour as u8, local.minute as u8)
}

/// Quetzal is a Windows app; elsewhere times stay in UTC.
#[cfg(not(windows))]
fn to_local(date: Date, hour: u8, minute: u8) -> (Date, u8, u8) {
    (date, hour, minute)
}

fn decode(part: &str) -> String {
    let bytes = part.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| part.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A `dronte://` link as a name and where it lives: `usuarios` and `local / app`.
pub fn dronte_name(uri: &str) -> Option<(String, String)> {
    let rest = uri.strip_prefix("dronte://")?;
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let mut parts: Vec<String> = rest
        .split('/')
        .filter(|p| !p.is_empty())
        .map(decode)
        .collect();
    if parts.is_empty() {
        return None;
    }
    let kind = parts.remove(0);
    let word = match kind.as_str() {
        "table" => "Tabla",
        "query" => "Consulta",
        "connection" => "Conexión",
        _ => "Dronte",
    };
    let name = match parts.pop() {
        Some(last) if kind == "query" && parts.is_empty() => format!("{word} {last}"),
        Some(last) => last,
        None => word.to_string(),
    };
    Some((name, parts.join(" / ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_a_person_would_say_them() {
        let day = |t| Date::parse(t).unwrap();
        let today = day("2026-12-24");
        assert_eq!(time_label(today, 13, 55, today), "Hoy 13:55");
        assert_eq!(time_label(day("2026-12-23"), 9, 0, today), "Ayer 09:00");
        assert_eq!(time_label(day("2026-12-22"), 15, 35, today), "22 dic 15:35");
        assert_eq!(
            time_label(day("2025-01-02"), 0, 5, today),
            "2 ene 2025 00:05"
        );
        assert_eq!(log_time("ayer", today), "ayer");
    }

    #[test]
    fn dronte_links_have_a_name() {
        let name = |u| dronte_name(u).unwrap();
        assert_eq!(
            name("dronte://table/local/app/usuarios"),
            ("usuarios".into(), "local / app".into())
        );
        assert_eq!(
            name("dronte://query/7"),
            ("Consulta 7".into(), String::new())
        );
        assert_eq!(name("dronte://table/mi%20base/t").1, "mi base");
        assert_eq!(dronte_name("https://x"), None);
    }
}
