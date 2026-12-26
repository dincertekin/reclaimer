//! Turning values into text the way Finder does: sizes, counts, dates, paths.

use std::path::Path;

use crate::fs::Timestamp;

/// "7 Nov 2026"
pub fn format_day(t: Timestamp) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = MONTHS
        .get((t.month as usize).wrapping_sub(1))
        .unwrap_or(&"");
    format!("{} {month} {}", t.day, t.year)
}

/// "7 Nov 2026 at 14:02"
pub fn format_date(t: Timestamp) -> String {
    format!("{} at {:02}:{:02}", format_day(t), t.hour, t.minute)
}

/// Sizes the way Finder shows them: decimal units.
pub fn format_size(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{:.0} KB", b / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", b / 1e6),
        1_000_000_000..1_000_000_000_000 => format!("{:.1} GB", b / 1e9),
        _ => format!("{:.1} TB", b / 1e12),
    }
}

/// 1284 → "1,284"
pub fn format_count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", format_count(n), if n == 1 { one } else { many })
}

/// "about 3 min left"
pub fn format_remaining(seconds: f64) -> String {
    let minutes = (seconds / 60.0).round() as u64;
    match minutes {
        0 => "less than a minute left".into(),
        1..60 => format!("about {minutes} min left"),
        _ => format!("about {} hr {} min left", minutes / 60, minutes % 60),
    }
}

/// /Users/me/Documents → ~/Documents
pub fn pretty_path(path: &Path) -> String {
    match std::env::home_dir().and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf))
    {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_like_finder() {
        assert_eq!(format_size(512), "512 bytes");
        assert_eq!(format_size(143_731), "144 KB");
        assert_eq!(format_size(6_333_041), "6.3 MB");
        assert_eq!(format_count(1284), "1,284");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1_000_000), "1,000,000");
        assert_eq!(plural(1, "file", "files"), "1 file");
        assert_eq!(format_remaining(3.0 * 60.0), "about 3 min left");
        assert_eq!(format_remaining(65.0 * 60.0), "about 1 hr 5 min left");
        assert_eq!(
            format_date(Timestamp {
                year: 2026,
                month: 11,
                day: 7,
                hour: 4,
                minute: 5
            }),
            "7 Nov 2026 at 04:05"
        );
    }
}
