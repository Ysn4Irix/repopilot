use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceFreshness {
    pub last_attempt: Option<DateTime<Utc>>,
    pub last_success: Option<DateTime<Utc>>,
    pub last_failed: bool,
    pub interval_seconds: i64,
}

/// Marks a source stale immediately after failure or after two missed scheduled intervals.
pub fn is_stale(freshness: &SourceFreshness, now: DateTime<Utc>) -> bool {
    if freshness.last_failed {
        return true;
    }
    let Some(last_ok) = freshness.last_success else {
        return true;
    };
    let threshold = Duration::seconds(freshness.interval_seconds.saturating_mul(2));
    now.signed_duration_since(last_ok) > threshold
}

/// Reserves 20% of the observed hourly rate budget for interactive user actions.
pub fn background_request_allowance(remaining: u32, limit: u32) -> u32 {
    let reserve = limit.div_ceil(5);
    remaining.saturating_sub(reserve)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_stale_after_two_intervals_or_failure() {
        let now = Utc::now();
        let fresh = SourceFreshness {
            last_attempt: Some(now - Duration::minutes(4)),
            last_success: Some(now - Duration::minutes(4)),
            last_failed: false,
            interval_seconds: 300,
        };
        assert!(!is_stale(&fresh, now));

        let overdue = SourceFreshness {
            last_success: Some(now - Duration::minutes(11)),
            ..fresh.clone()
        };
        assert!(is_stale(&overdue, now));

        let failed = SourceFreshness {
            last_failed: true,
            ..fresh
        };
        assert!(is_stale(&failed, now));
    }

    #[test]
    fn reserves_twenty_percent_for_interactive_requests() {
        assert_eq!(background_request_allowance(5000, 5000), 4000);
        assert_eq!(background_request_allowance(900, 5000), 0);
    }
}
