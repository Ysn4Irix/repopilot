use std::collections::HashSet;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::activity::ActivityKind;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationPreferences {
    pub enabled: bool,
    pub hide_private_subjects: bool,
    pub notify_commits: bool,
    pub notify_tags: bool,
    pub notify_rewrites: bool,
    pub burst_window_secs: i64,
}

impl Default for NotificationPreferences {
    fn default() -> Self {
        Self {
            enabled: false,
            hide_private_subjects: true,
            notify_commits: true,
            notify_tags: true,
            notify_rewrites: true,
            burst_window_secs: 30,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingAlert {
    pub event_id: String,
    pub repo_full_name: String,
    pub is_private: bool,
    pub kind: ActivityKind,
    pub detail: String,
    pub observed_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoalescedAlert {
    pub id: String,
    pub title: String,
    pub body: String,
    pub event_ids: Vec<String>,
    pub observed_at: Timestamp,
}

/// Deduplicates alerts, coalesces bursts, and hides private commit subjects when enabled (BULK-05).
pub fn coalesce_alerts(
    existing_seen_ids: &mut HashSet<String>,
    incoming: &[PendingAlert],
    prefs: &NotificationPreferences,
) -> Vec<CoalescedAlert> {
    if !prefs.enabled {
        return Vec::new();
    }

    let eligible: Vec<&PendingAlert> = incoming
        .iter()
        .filter(|a| match a.kind {
            ActivityKind::CommitObserved => prefs.notify_commits,
            ActivityKind::TagAdded | ActivityKind::TagMoved | ActivityKind::TagRemoved => {
                prefs.notify_tags
            }
            ActivityKind::HistoryRewritten => prefs.notify_rewrites,
        })
        .filter(|a| existing_seen_ids.insert(a.event_id.clone()))
        .collect();

    if eligible.is_empty() {
        return Vec::new();
    }

    let window = SignedDuration::from_secs(prefs.burst_window_secs.max(1));
    let mut sorted = eligible;
    sorted.sort_by_key(|a| a.observed_at);

    let mut groups: Vec<Vec<&PendingAlert>> = Vec::new();
    for alert in sorted {
        if let Some(last_group) = groups.last_mut()
            && let Some(anchor) = last_group.first()
            && alert.observed_at.duration_since(anchor.observed_at) <= window
        {
            last_group.push(alert);
            continue;
        }
        groups.push(vec![alert]);
    }

    groups
        .into_iter()
        .map(|grp| {
            let first = grp[0];
            let event_ids: Vec<String> = grp.iter().map(|a| a.event_id.clone()).collect();
            if grp.len() == 1 {
                let body = if first.is_private && prefs.hide_private_subjects {
                    "New activity on private repository (details hidden).".to_owned()
                } else {
                    first.detail.clone()
                };
                CoalescedAlert {
                    id: format!("alert-{}", first.event_id),
                    title: format!("RepoPilot: {}", first.repo_full_name),
                    body,
                    event_ids,
                    observed_at: first.observed_at,
                }
            } else {
                let has_private = grp.iter().any(|a| a.is_private);
                let body = if has_private && prefs.hide_private_subjects {
                    format!("{} updates detected (private details hidden).", grp.len())
                } else {
                    format!("{} updates across monitored repositories.", grp.len())
                };
                CoalescedAlert {
                    id: format!("burst-{}-{}", first.event_id, grp.len()),
                    title: "RepoPilot updates".to_owned(),
                    body,
                    event_ids,
                    observed_at: first.observed_at,
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t18_notification_coalescing_dedup_and_private_redaction() {
        let now = Timestamp::now();
        let mut seen = HashSet::new();
        let alerts = vec![
            PendingAlert {
                event_id: "e1".to_owned(),
                repo_full_name: "acme/secret".to_owned(),
                is_private: true,
                kind: ActivityKind::CommitObserved,
                detail: "secret commit subject".to_owned(),
                observed_at: now,
            },
            PendingAlert {
                event_id: "e1".to_owned(),
                repo_full_name: "acme/secret".to_owned(),
                is_private: true,
                kind: ActivityKind::CommitObserved,
                detail: "secret commit subject".to_owned(),
                observed_at: now + SignedDuration::from_secs(2),
            },
        ];

        // Disabled by default -> zero notifications emitted.
        let off = NotificationPreferences::default();
        assert!(off.hide_private_subjects);
        assert!(coalesce_alerts(&mut seen, &alerts, &off).is_empty());

        // Single private alert redacts commit subject when hide_private_subjects is true.
        let on = NotificationPreferences {
            enabled: true,
            ..NotificationPreferences::default()
        };
        let out = coalesce_alerts(&mut seen, &alerts, &on);
        assert_eq!(out.len(), 1);
        assert!(!out[0].body.contains("secret commit subject"));
        assert!(out[0].body.contains("private"));

        // Replaying same ID emits nothing.
        assert!(coalesce_alerts(&mut seen, &alerts, &on).is_empty());

        // Burst within window coalesces into a single summary alert.
        let burst = vec![
            PendingAlert {
                event_id: "b1".to_owned(),
                repo_full_name: "acme/pub1".to_owned(),
                is_private: false,
                kind: ActivityKind::CommitObserved,
                detail: "feat: one".to_owned(),
                observed_at: now + SignedDuration::from_secs(60),
            },
            PendingAlert {
                event_id: "b2".to_owned(),
                repo_full_name: "acme/pub2".to_owned(),
                is_private: false,
                kind: ActivityKind::TagAdded,
                detail: "v2.0.0".to_owned(),
                observed_at: now + SignedDuration::from_secs(70),
            },
        ];
        let grouped = coalesce_alerts(&mut seen, &burst, &on);
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped[0].event_ids.len(), 2);
        assert!(grouped[0].body.contains("2 updates"));
    }
}
