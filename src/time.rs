//! Dates are stored in UTC by SQLite (`datetime('now')`) and shown in the
//! shop's own time zone (`store.timezone` in the config, e.g. "America/Lima").

use jiff::civil::DateTime;
use jiff::tz::TimeZone;

/// Checks that a zone name is a real IANA name (used when loading the config).
pub fn is_valid_zone(name: &str) -> bool {
    TimeZone::get(name).is_ok()
}

/// `"2026-12-04 07:33:10"` (UTC) → `"2026-12-04 02:33"` in `zone`.
/// If anything cannot be parsed, the original text is returned untouched.
pub fn local_minute(utc: &str, zone: &str) -> String {
    convert(utc, zone).unwrap_or_else(|| utc.to_string())
}

fn convert(utc: &str, zone: &str) -> Option<String> {
    let naive: DateTime = utc.trim().parse::<DateTime>().ok().or_else(|| {
        // SQLite writes a space, not a "T", between date and time.
        utc.trim().replace(' ', "T").parse::<DateTime>().ok()
    })?;
    let local = naive
        .to_zoned(TimeZone::UTC)
        .ok()?
        .with_time_zone(TimeZone::get(zone).ok()?);
    Some(local.strftime("%Y-%m-%d %H:%M").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_becomes_lima_time() {
        assert_eq!(
            local_minute("2026-12-04 07:33:10", "America/Lima"),
            "2026-12-04 02:33"
        );
    }

    #[test]
    fn the_date_can_change_across_midnight() {
        assert_eq!(
            local_minute("2026-12-04 03:30:00", "America/Lima"),
            "2026-12-03 22:30"
        );
    }

    #[test]
    fn utc_zone_keeps_the_time() {
        assert_eq!(
            local_minute("2026-12-04 07:33:10", "UTC"),
            "2026-12-04 07:33"
        );
    }

    #[test]
    fn zones_with_daylight_saving_follow_the_calendar() {
        assert_eq!(
            local_minute("2026-07-01 12:00:00", "Europe/Madrid"),
            "2026-07-01 14:00"
        );
        assert_eq!(
            local_minute("2026-01-01 12:00:00", "Europe/Madrid"),
            "2026-01-01 13:00"
        );
    }

    #[test]
    fn garbage_is_returned_as_is() {
        assert_eq!(local_minute("not a date", "America/Lima"), "not a date");
        assert_eq!(
            local_minute("2026-12-04 07:33:10", "Nowhere/City"),
            "2026-12-04 07:33:10"
        );
    }

    #[test]
    fn validates_zone_names() {
        assert!(is_valid_zone("America/Lima"));
        assert!(!is_valid_zone("Lima"));
        assert!(!is_valid_zone(""));
    }
}
