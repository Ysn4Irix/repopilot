use serde::{Deserialize, Serialize};
use url::Url;

/// Canonical GitHub repository identity keyed by normalized host and numeric GitHub ID.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RepoIdentity {
    pub host: String,
    pub github_repo_id: u64,
}

impl RepoIdentity {
    pub fn github_com(github_repo_id: u64) -> Self {
        Self {
            host: "github.com".to_owned(),
            github_repo_id,
        }
    }
}

/// Stable identifier for a single local working tree or linked worktree.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CheckoutId(pub String);

/// Stable identifier for a shared Git common directory across linked worktrees.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SharedGitDirId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RemoteTransport {
    Https,
    Ssh,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedRemote {
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub transport: RemoteTransport,
    pub has_embedded_credentials: bool,
}

impl NormalizedRemote {
    pub fn canonical_https_url(&self) -> String {
        format!("https://{}/{}/{}.git", self.host, self.owner, self.repo)
    }
}

/// Normalizes HTTPS and SSH GitHub remote URLs for display matching without guessing push rights.
pub fn normalize_github_remote(raw: &str) -> Option<NormalizedRemote> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(rest) = trimmed.strip_prefix("git@") {
        let (host, path) = rest.split_once(':')?;
        let (owner, repo) = split_owner_repo(path)?;
        return Some(NormalizedRemote {
            host: host.to_ascii_lowercase(),
            owner,
            repo,
            transport: RemoteTransport::Ssh,
            has_embedded_credentials: false,
        });
    }

    let parsed = Url::parse(trimmed).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let has_creds = !parsed.username().is_empty() || parsed.password().is_some();
    let transport = match parsed.scheme() {
        "https" => RemoteTransport::Https,
        "ssh" => RemoteTransport::Ssh,
        _ => RemoteTransport::Unsupported,
    };
    let (owner, repo) = split_owner_repo(parsed.path())?;
    Some(NormalizedRemote {
        host,
        owner,
        repo,
        transport,
        has_embedded_credentials: has_creds,
    })
}

fn split_owner_repo(path: &str) -> Option<(String, String)> {
    let cleaned = path.trim_matches('/');
    let mut parts = cleaned.split('/');
    let owner = parts.next()?.trim();
    let repo_raw = parts.next()?.trim();
    if parts.next().is_some() || owner.is_empty() || repo_raw.is_empty() {
        return None;
    }
    let repo = repo_raw.strip_suffix(".git").unwrap_or(repo_raw);
    if repo.is_empty() {
        return None;
    }
    Some((owner.to_ascii_lowercase(), repo.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_https_and_ssh_remotes_to_same_slug() {
        let https = normalize_github_remote("https://github.com/Acme/Repo.git");
        let ssh = normalize_github_remote("git@github.com:acme/repo.git");
        let ssh_url = normalize_github_remote("ssh://git@github.com/acme/repo");
        assert!(https.is_some());
        assert!(ssh.is_some());
        assert!(ssh_url.is_some());

        if let (Some(a), Some(b), Some(c)) = (https, ssh, ssh_url) {
            assert_eq!(a.host, "github.com");
            assert_eq!(a.owner, b.owner);
            assert_eq!(a.repo, b.repo);
            assert_eq!(a.owner, c.owner);
            assert_eq!(a.transport, RemoteTransport::Https);
            assert_eq!(b.transport, RemoteTransport::Ssh);
            assert_eq!(c.transport, RemoteTransport::Ssh);
            assert!(!a.has_embedded_credentials);
            assert!(c.has_embedded_credentials);
        }
    }

    #[test]
    fn flags_embedded_https_credentials() {
        let parsed = normalize_github_remote("https://user:secret@github.com/acme/api.git");
        assert!(parsed.is_some());
        if let Some(remote) = parsed {
            assert!(remote.has_embedded_credentials);
            assert_eq!(
                remote.canonical_https_url(),
                "https://github.com/acme/api.git"
            );
        }
    }

    #[test]
    fn rejects_extra_path_segments_or_empty_urls() {
        assert!(normalize_github_remote("").is_none());
        assert!(normalize_github_remote("https://github.com/acme/api/extra").is_none());
        assert!(normalize_github_remote("not-a-url").is_none());
    }
}
