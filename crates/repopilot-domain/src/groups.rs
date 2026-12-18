use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const MAX_GROUP_NAME_LEN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedGroup {
    pub group_id: String,
    pub name: String,
    pub checkout_ids: Vec<String>,
    pub repo_ids: Vec<u64>,
    pub created_at: DateTime<Utc>,
}

/// Validates and trims a saved group label before persisting.
pub fn normalize_group_name(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Group name cannot be empty.");
    }
    if trimmed.chars().count() > MAX_GROUP_NAME_LEN {
        return Err("Group name must be 64 characters or fewer.");
    }
    Ok(trimmed.to_owned())
}

pub fn group_matches_checkout(
    group: &SavedGroup,
    checkout_id: &str,
    linked_repo_id: Option<u64>,
) -> bool {
    group.checkout_ids.iter().any(|id| id == checkout_id)
        || linked_repo_id.is_some_and(|rid| group.repo_ids.contains(&rid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_group_names_and_matches_members() {
        assert!(normalize_group_name("   ").is_err());
        assert!(normalize_group_name(&"a".repeat(65)).is_err());
        assert_eq!(
            normalize_group_name("  Core APIs  "),
            Ok("Core APIs".to_owned())
        );

        let group = SavedGroup {
            group_id: "grp-1".to_owned(),
            name: "Core APIs".to_owned(),
            checkout_ids: vec!["c:\\dev\\api".to_owned()],
            repo_ids: vec![42],
            created_at: Utc::now(),
        };
        assert!(group_matches_checkout(&group, "c:\\dev\\api", None));
        assert!(group_matches_checkout(&group, "c:\\other", Some(42)));
        assert!(!group_matches_checkout(&group, "c:\\other", Some(99)));
    }
}
