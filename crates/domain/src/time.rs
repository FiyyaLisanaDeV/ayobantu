//! Timezone helpers: store UTC, display and group daily hospital quotas in WITA (`Asia/Makassar`).

use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Asia::Makassar;
use chrono_tz::Tz;

/// Convert a UTC timestamp to WITA (`Asia/Makassar`, UTC+8).
pub fn to_wita(dt: DateTime<Utc>) -> DateTime<Tz> {
    dt.with_timezone(&Makassar)
}

/// Return the calendar date in WITA (used for `hospitals.daily_quota` grouping).
pub fn wita_date(dt: DateTime<Utc>) -> NaiveDate {
    to_wita(dt).date_naive()
}

/// Format a UTC timestamp for human display in WITA, e.g. `01 Jan 2027, 16:40 WITA`.
pub fn format_wita_datetime(dt: DateTime<Utc>) -> String {
    to_wita(dt).format("%d %b %Y, %H:%M WITA").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn utc_to_wita_rolls_over_midnight_correctly() {
        let utc = Utc.with_ymd_and_hms(2027, 1, 1, 17, 30, 0).single();
        assert!(utc.is_some());
        if let Some(dt) = utc {
            assert_eq!(
                wita_date(dt),
                NaiveDate::from_ymd_opt(2027, 1, 2).unwrap_or_default()
            );
            assert_eq!(format_wita_datetime(dt), "02 Jan 2027, 01:30 WITA");
        }
    }
}
