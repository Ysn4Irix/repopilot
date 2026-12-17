use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use chrono::{DateTime, Utc};
use repopilot_app::ports::PortError;
use repopilot_domain::activity::{TagEntry, TagSnapshot};
use repopilot_domain::identity::RepoIdentity;
use repopilot_domain::monitoring::{CommitSummary, GitHubRepoRecord};
use reqwest::header::{ACCEPT, AUTHORIZATION, ETAG, HeaderMap, IF_NONE_MATCH, LINK, USER_AGENT};
use reqwest::{Client, StatusCode, redirect};
use serde::Deserialize;
use url::Url;

pub const GITHUB_API_BASE: &str = "https://api.github.com";
pub const GITHUB_API_VERSION: &str = "2022-11-28";
pub const API_VERSION_HEADER: &str = "X-GitHub-Api-Version";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RateLimitInfo {
    pub limit: Option<u32>,
    pub remaining: Option<u32>,
    pub reset_epoch: Option<u64>,
    pub retry_after_secs: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
pub struct GitHubUser {
    pub id: u64,
    pub login: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
pub struct GitHubRepoSummary {
    pub id: u64,
    pub full_name: String,
    pub default_branch: String,
    pub archived: bool,
    pub private: bool,
    #[serde(default)]
    pub fork: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
pub struct GitRefItem {
    #[serde(rename = "ref")]
    pub ref_name: String,
    pub object: GitRefObject,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
pub struct GitRefObject {
    pub sha: String,
    #[serde(rename = "type")]
    pub object_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
struct AnnotatedTagObject {
    object: GitRefObject,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
struct ApiCommitItem {
    sha: String,
    commit: ApiCommitInner,
    #[serde(default)]
    parents: Vec<ApiCommitParent>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
struct ApiCommitInner {
    message: String,
    author: Option<ApiCommitAuthor>,
    committer: Option<ApiCommitAuthor>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
struct ApiCommitAuthor {
    name: Option<String>,
    date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
struct ApiCommitParent {
    sha: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConditionalFetch<T> {
    NotModified,
    Updated {
        body: T,
        etag: Option<String>,
        next_link: Option<String>,
        rate: RateLimitInfo,
    },
}

#[derive(Debug, Clone)]
pub struct PaginatedInventoryOutcome {
    pub repos: Vec<GitHubRepoRecord>,
    pub complete: bool,
    pub etag: Option<String>,
    pub rate: RateLimitInfo,
    pub partial_error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TagSnapshotOutcome {
    pub snapshot: TagSnapshot,
    pub complete: bool,
    pub peels_fetched: usize,
    pub rate: RateLimitInfo,
    pub error: Option<String>,
}

/// Parses RFC 8288 Link header and returns the `rel="next"` URL when present.
pub fn parse_next_link_header(value: &str) -> Option<String> {
    for part in value.split(',') {
        let mut segments = part.trim().split(';');
        let Some(url_part) = segments.next() else {
            continue;
        };
        let is_next = segments.any(|s| {
            let trimmed = s.trim();
            trimmed == "rel=\"next\"" || trimmed == "rel=next"
        });
        if is_next {
            let cleaned = url_part
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>');
            if !cleaned.is_empty() {
                return Some(cleaned.to_owned());
            }
        }
    }
    None
}

pub fn parse_rate_limit_headers(headers: &HeaderMap) -> RateLimitInfo {
    let parse_u32 = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u32>().ok())
    };
    let parse_u64 = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
    };
    RateLimitInfo {
        limit: parse_u32("x-ratelimit-limit"),
        remaining: parse_u32("x-ratelimit-remaining"),
        reset_epoch: parse_u64("x-ratelimit-reset"),
        retry_after_secs: parse_u64("retry-after"),
    }
}

/// Percent-encodes branch/tag names (including slashes) for single-segment REST paths.
pub fn encode_ref_segment(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for byte in name.bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if unreserved {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

/// Estimates REST calls needed to peel uncached annotated tags without re-fetching known SHAs.
pub fn plan_annotated_tag_peels(
    refs: &[GitRefItem],
    cached_peels: &HashMap<String, String>,
) -> Vec<String> {
    refs.iter()
        .filter(|item| item.object.object_type == "tag")
        .filter(|item| !cached_peels.contains_key(&item.object.sha))
        .map(|item| item.object.sha.clone())
        .collect()
}

/// Thin reqwest client preserving raw ETag, Link, and rate-limit headers with redirects disabled (SEC-03).
#[derive(Debug, Clone)]
pub struct GitHubRestAdapter {
    client: Client,
    base_url: String,
    allow_insecure_loopback_for_tests: bool,
}

impl GitHubRestAdapter {
    pub fn github_com() -> Result<Self, PortError> {
        let client = Client::builder()
            .redirect(redirect::Policy::none())
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| PortError::Network(e.to_string()))?;
        Ok(Self {
            client,
            base_url: GITHUB_API_BASE.to_owned(),
            allow_insecure_loopback_for_tests: false,
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test_loopback(base_url: String) -> Result<Self, PortError> {
        let client = Client::builder()
            .redirect(redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()
            .map_err(|e| PortError::Network(e.to_string()))?;
        Ok(Self {
            client,
            base_url,
            allow_insecure_loopback_for_tests: true,
        })
    }

    fn validate_origin(&self, target_url: &str) -> Result<Url, PortError> {
        let base = Url::parse(&self.base_url).map_err(|e| PortError::Network(e.to_string()))?;
        let target = Url::parse(target_url).map_err(|e| PortError::Network(e.to_string()))?;
        if !self.allow_insecure_loopback_for_tests && target.scheme() != "https" {
            return Err(PortError::Rejected(
                "refusing non-HTTPS GitHub API URL".to_owned(),
            ));
        }
        if target.origin() != base.origin() {
            return Err(PortError::Rejected(format!(
                "refusing cross-origin API request to {}",
                target.origin().ascii_serialization()
            )));
        }
        Ok(target)
    }

    async fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        token: &str,
        etag: Option<&str>,
    ) -> Result<ConditionalFetch<T>, PortError> {
        let target = self.validate_origin(url)?;
        let mut req = self
            .client
            .get(target)
            .header(ACCEPT, "application/vnd.github+json")
            .header(API_VERSION_HEADER, GITHUB_API_VERSION)
            .header(USER_AGENT, "RepoPilot/0.1")
            .header(AUTHORIZATION, format!("Bearer {token}"));
        if let Some(tag) = etag {
            req = req.header(IF_NONE_MATCH, tag);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| PortError::Network(e.to_string()))?;
        let status = resp.status();
        let headers = resp.headers().clone();
        let rate = parse_rate_limit_headers(&headers);

        // Check 304 before is_redirection() because HTTP 304 falls in the 3xx range.
        if status == StatusCode::NOT_MODIFIED {
            return Ok(ConditionalFetch::NotModified);
        }
        if status.is_redirection() {
            return Err(PortError::Rejected(format!(
                "unexpected redirect ({status}) rejected by policy"
            )));
        }
        if status == StatusCode::UNAUTHORIZED {
            return Err(PortError::Rejected(
                "authentication failed (401)".to_owned(),
            ));
        }
        if status == StatusCode::TOO_MANY_REQUESTS
            || (status == StatusCode::FORBIDDEN && rate.remaining == Some(0))
        {
            return Err(PortError::Network(format!(
                "rate limited ({status}); retry_after={:?} reset={:?}",
                rate.retry_after_secs, rate.reset_epoch
            )));
        }
        if status == StatusCode::NOT_FOUND {
            return Err(PortError::Rejected(
                "not found or inaccessible (404)".to_owned(),
            ));
        }
        if !status.is_success() {
            return Err(PortError::Network(format!("GitHub API error {status}")));
        }

        let next_etag = headers
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let next_link = headers
            .get(LINK)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_next_link_header);
        let body: T = resp
            .json()
            .await
            .map_err(|e| PortError::Network(e.to_string()))?;

        Ok(ConditionalFetch::Updated {
            body,
            etag: next_etag,
            next_link,
            rate,
        })
    }

    pub async fn fetch_authenticated_user(
        &self,
        token: &str,
    ) -> Result<(GitHubUser, RateLimitInfo), PortError> {
        let url = format!("{}/user", self.base_url);
        match self.get_json::<GitHubUser>(&url, token, None).await? {
            ConditionalFetch::Updated { body, rate, .. } => Ok((body, rate)),
            ConditionalFetch::NotModified => {
                Err(PortError::Network("unexpected 304 for /user".to_owned()))
            }
        }
    }

    pub async fn fetch_repos_page(
        &self,
        page_url: Option<&str>,
        token: &str,
        etag: Option<&str>,
    ) -> Result<ConditionalFetch<Vec<GitHubRepoSummary>>, PortError> {
        let default_url = format!("{}/user/repos?per_page=100", self.base_url);
        self.get_json(page_url.unwrap_or(&default_url), token, etag)
            .await
    }

    /// Walks all inventory pages, preserving earlier pages if a later page fails (INV-01).
    pub async fn fetch_all_repos_paginated(
        &self,
        connection_id: &str,
        owner_scope: &str,
        token: &str,
        etag: Option<&str>,
    ) -> Result<Option<PaginatedInventoryOutcome>, PortError> {
        let scope_lower = owner_scope.trim().to_ascii_lowercase();
        let mut next_url: Option<String> = None;
        let mut seen_ids = std::collections::HashSet::new();
        let mut repos = Vec::new();
        let mut first_etag = None;
        let mut last_rate = RateLimitInfo {
            limit: None,
            remaining: None,
            reset_epoch: None,
            retry_after_secs: None,
        };
        let mut page_index = 0usize;

        loop {
            let page_etag = if page_index == 0 { etag } else { None };
            match self
                .fetch_repos_page(next_url.as_deref(), token, page_etag)
                .await
            {
                Ok(ConditionalFetch::NotModified) if page_index == 0 => {
                    return Ok(None);
                }
                Ok(ConditionalFetch::NotModified) => {
                    return Ok(Some(PaginatedInventoryOutcome {
                        repos,
                        complete: false,
                        etag: first_etag,
                        rate: last_rate,
                        partial_error: Some(
                            "Unexpected 304 on subsequent inventory page.".to_owned(),
                        ),
                    }));
                }
                Ok(ConditionalFetch::Updated {
                    body,
                    etag: next_etag,
                    next_link,
                    rate,
                }) => {
                    if page_index == 0 {
                        first_etag = next_etag;
                    }
                    last_rate = rate;
                    for item in body {
                        if !seen_ids.insert(item.id) {
                            continue;
                        }
                        let (owner, name) = item
                            .full_name
                            .split_once('/')
                            .map(|(o, n)| (o.to_owned(), n.to_owned()))
                            .unwrap_or_else(|| (String::new(), item.full_name.clone()));
                        if !scope_lower.is_empty() && !owner.eq_ignore_ascii_case(&scope_lower) {
                            continue;
                        }
                        repos.push(GitHubRepoRecord {
                            identity: RepoIdentity::github_com(item.id),
                            connection_id: connection_id.to_owned(),
                            full_name: item.full_name,
                            owner,
                            name,
                            default_branch: item.default_branch,
                            is_private: item.private,
                            is_archived: item.archived,
                            is_fork: item.fork,
                            monitored: true,
                            is_favorite: false,
                            last_checked_at: Some(Utc::now()),
                            last_error: None,
                            last_etag: None,
                            latest_commit_oid: None,
                            latest_commit_subject: None,
                            latest_commit_time: None,
                            latest_tag_name: None,
                            latest_tag_observed_at: None,
                            tag_scan_incomplete: false,
                        });
                    }
                    if let Some(link) = next_link {
                        next_url = Some(link);
                        page_index += 1;
                    } else {
                        return Ok(Some(PaginatedInventoryOutcome {
                            repos,
                            complete: true,
                            etag: first_etag,
                            rate: last_rate,
                            partial_error: None,
                        }));
                    }
                }
                Err(err) if page_index > 0 => {
                    return Ok(Some(PaginatedInventoryOutcome {
                        repos,
                        complete: false,
                        etag: None,
                        rate: last_rate,
                        partial_error: Some(err.to_string()),
                    }));
                }
                Err(err) => return Err(err),
            }
        }
    }

    pub async fn fetch_branch_ref_oid(
        &self,
        owner: &str,
        repo: &str,
        branch: &str,
        token: &str,
    ) -> Result<(Option<String>, RateLimitInfo), PortError> {
        let encoded = encode_ref_segment(branch);
        let url = format!(
            "{}/repos/{owner}/{repo}/git/ref/heads/{encoded}",
            self.base_url
        );
        match self.get_json::<GitRefItem>(&url, token, None).await {
            Ok(ConditionalFetch::Updated { body, rate, .. }) => Ok((Some(body.object.sha), rate)),
            Ok(ConditionalFetch::NotModified) => Ok((None, empty_rate())),
            Err(PortError::Rejected(msg)) if msg.contains("404") => Ok((None, empty_rate())),
            Err(err) => Err(err),
        }
    }

    pub async fn fetch_commits(
        &self,
        owner: &str,
        repo: &str,
        repo_id: u64,
        sha_or_branch: &str,
        token: &str,
        etag: Option<&str>,
    ) -> Result<ConditionalFetch<(Vec<CommitSummary>, bool)>, PortError> {
        let encoded = encode_ref_segment(sha_or_branch);
        let url = format!(
            "{}/repos/{owner}/{repo}/commits?sha={encoded}&per_page=50",
            self.base_url
        );
        match self
            .get_json::<Vec<ApiCommitItem>>(&url, token, etag)
            .await?
        {
            ConditionalFetch::NotModified => Ok(ConditionalFetch::NotModified),
            ConditionalFetch::Updated {
                body,
                etag,
                next_link,
                rate,
            } => {
                let page_complete = next_link.is_none();
                let commits = body
                    .into_iter()
                    .map(|item| {
                        let subject = item.commit.message.lines().next().unwrap_or("").to_owned();
                        let author = item
                            .commit
                            .author
                            .as_ref()
                            .and_then(|a| a.name.clone())
                            .unwrap_or_else(|| "unknown".to_owned());
                        let date_raw = item
                            .commit
                            .committer
                            .as_ref()
                            .and_then(|c| c.date.as_deref())
                            .or_else(|| {
                                item.commit.author.as_ref().and_then(|a| a.date.as_deref())
                            });
                        let committed_at = date_raw
                            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                            .map_or_else(Utc::now, |dt| dt.with_timezone(&Utc));
                        CommitSummary {
                            repo: RepoIdentity::github_com(repo_id),
                            oid: item.sha,
                            parent_oids: item.parents.into_iter().map(|p| p.sha).collect(),
                            subject,
                            author,
                            committed_at,
                        }
                    })
                    .collect();
                Ok(ConditionalFetch::Updated {
                    body: (commits, page_complete),
                    etag,
                    next_link,
                    rate,
                })
            }
        }
    }

    /// Fetches all tag refs and peels only uncached annotated tag SHAs; marks incomplete on any failure (ACT-03/04).
    pub async fn fetch_tag_snapshot(
        &self,
        owner: &str,
        repo: &str,
        token: &str,
        generation: u64,
        cached_peels: &mut HashMap<String, String>,
    ) -> Result<TagSnapshotOutcome, PortError> {
        let url = format!(
            "{}/repos/{owner}/{repo}/git/matching-refs/tags",
            self.base_url
        );
        let (refs, rate) = match self.get_json::<Vec<GitRefItem>>(&url, token, None).await {
            Ok(ConditionalFetch::Updated { body, rate, .. }) => (body, rate),
            Ok(ConditionalFetch::NotModified) => (Vec::new(), empty_rate()),
            Err(err) => return Err(err),
        };

        let mut peels_fetched = 0usize;
        let mut complete = true;
        let mut error = None;
        let mut tags = BTreeMap::new();

        for item in refs {
            let peeled_target = if item.object.object_type == "tag" {
                if let Some(cached) = cached_peels.get(&item.object.sha) {
                    Some(cached.clone())
                } else {
                    let tag_url = format!(
                        "{}/repos/{owner}/{repo}/git/tags/{}",
                        self.base_url, item.object.sha
                    );
                    match self
                        .get_json::<AnnotatedTagObject>(&tag_url, token, None)
                        .await
                    {
                        Ok(ConditionalFetch::Updated { body, .. }) => {
                            peels_fetched += 1;
                            cached_peels.insert(item.object.sha.clone(), body.object.sha.clone());
                            Some(body.object.sha)
                        }
                        Ok(ConditionalFetch::NotModified) => None,
                        Err(err) => {
                            complete = false;
                            error = Some(err.to_string());
                            None
                        }
                    }
                }
            } else {
                None
            };
            tags.insert(
                item.ref_name.clone(),
                TagEntry {
                    full_ref: item.ref_name,
                    object_id: item.object.sha,
                    object_type: item.object.object_type,
                    peeled_target,
                },
            );
        }

        Ok(TagSnapshotOutcome {
            snapshot: TagSnapshot {
                generation,
                observed_at: Utc::now(),
                tags,
            },
            complete,
            peels_fetched,
            rate,
            error,
        })
    }
}

fn empty_rate() -> RateLimitInfo {
    RateLimitInfo {
        limit: None,
        remaining: None,
        reset_epoch: None,
        retry_after_secs: None,
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[test]
    fn encodes_slash_refs_and_estimates_tag_peels() {
        assert_eq!(encode_ref_segment("release/v2.0"), "release%2Fv2.0");
        let refs = vec![
            GitRefItem {
                ref_name: "refs/tags/v1".to_owned(),
                object: GitRefObject {
                    sha: "cached_sha".to_owned(),
                    object_type: "tag".to_owned(),
                },
            },
            GitRefItem {
                ref_name: "refs/tags/v2".to_owned(),
                object: GitRefObject {
                    sha: "new_sha".to_owned(),
                    object_type: "tag".to_owned(),
                },
            },
            GitRefItem {
                ref_name: "refs/tags/v3".to_owned(),
                object: GitRefObject {
                    sha: "light_sha".to_owned(),
                    object_type: "commit".to_owned(),
                },
            },
        ];
        let cache = HashMap::from([("cached_sha".to_owned(), "commit_1".to_owned())]);
        assert_eq!(
            plan_annotated_tag_peels(&refs, &cache),
            vec!["new_sha".to_owned()]
        );
    }

    #[tokio::test]
    async fn handles_pagination_304_redirect_and_rate_limit() {
        let page1_body = serde_json::to_string(&vec![GitHubRepoSummary {
            id: 1,
            full_name: "acme/api".to_owned(),
            default_branch: "main".to_owned(),
            archived: false,
            private: true,
            fork: false,
        }])
        .unwrap_or_default();

        let Ok(listener) = TcpListener::bind("127.0.0.1:0").await else {
            panic!("bind failed");
        };
        let Ok(addr) = listener.local_addr() else {
            panic!("local_addr failed");
        };
        let base = format!("http://{addr}");
        let next_url = format!("{base}/user/repos?page=2");
        let next_url_for_server = next_url.clone();
        tokio::spawn(async move {
            let responses = vec![
                (
                    200u16,
                    vec![
                        ("ETag", "\"etag-1\"".to_owned()),
                        ("Link", format!("<{next_url_for_server}>; rel=\"next\"")),
                        ("x-ratelimit-limit", "5000".to_owned()),
                        ("x-ratelimit-remaining", "4999".to_owned()),
                    ],
                    page1_body,
                ),
                (304, vec![], String::new()),
                (
                    302,
                    vec![("Location", "https://evil.example/steal".to_owned())],
                    String::new(),
                ),
                (429, vec![("retry-after", "60".to_owned())], "{}".to_owned()),
            ];
            for (status, headers, body) in responses {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let mut raw = if status == 304 {
                    "HTTP/1.1 304 Not Modified\r\nConnection: close\r\n".to_owned()
                } else {
                    format!(
                        "HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                        body.len()
                    )
                };
                for (k, v) in headers {
                    raw.push_str(&format!("{k}: {v}\r\n"));
                }
                raw.push_str("\r\n");
                if status != 304 {
                    raw.push_str(&body);
                }
                let _ = sock.write_all(raw.as_bytes()).await;
            }
        });

        let Ok(adapter) = GitHubRestAdapter::for_test_loopback(base.clone()) else {
            panic!("adapter failed");
        };
        let first = adapter.fetch_repos_page(None, "tok", None).await;
        assert!(
            matches!(
                first,
                Ok(ConditionalFetch::Updated { ref next_link, ref etag, .. })
                    if next_link.as_deref() == Some(next_url.as_str())
                    && etag.as_deref() == Some("\"etag-1\"")
            ),
            "first={first:?}"
        );
        let second = adapter
            .fetch_repos_page(None, "tok", Some("\"etag-1\""))
            .await;
        assert!(
            matches!(second, Ok(ConditionalFetch::NotModified)),
            "second={second:?}"
        );

        let redirected = adapter.fetch_repos_page(None, "tok", None).await;
        assert!(
            matches!(redirected, Err(PortError::Rejected(_))),
            "redirected={redirected:?}"
        );

        let throttled = adapter.fetch_repos_page(None, "tok", None).await;
        assert!(matches!(throttled, Err(PortError::Network(msg)) if msg.contains("rate limited")));

        let cross = adapter
            .fetch_repos_page(Some("https://evil.example/user/repos"), "tok", None)
            .await;
        assert!(matches!(cross, Err(PortError::Rejected(_))));
    }

    #[tokio::test]
    async fn t01_loads_235_repos_across_3_pages_and_preserves_partial_scan() {
        let mk_page = |start: u64, end: u64| {
            let items: Vec<GitHubRepoSummary> = (start..end)
                .map(|i| GitHubRepoSummary {
                    id: i,
                    full_name: format!("acme/repo-{i}"),
                    default_branch: "main".to_owned(),
                    archived: false,
                    private: i % 2 == 0,
                    fork: i % 10 == 0,
                })
                .collect();
            serde_json::to_string(&items).unwrap_or_default()
        };
        let p1 = mk_page(1, 101);
        let p2 = mk_page(101, 201);
        let p3 = mk_page(201, 236);
        let p1_partial = mk_page(1, 101);

        let Ok(listener) = TcpListener::bind("127.0.0.1:0").await else {
            panic!("bind failed");
        };
        let Ok(addr) = listener.local_addr() else {
            panic!("addr failed");
        };
        let base = format!("http://{addr}");
        let p2_url = format!("{base}/user/repos?page=2");
        let p3_url = format!("{base}/user/repos?page=3");
        let p2_url_b = p2_url.clone();

        tokio::spawn(async move {
            let responses = vec![
                (200, vec![("Link", format!("<{p2_url}>; rel=\"next\""))], p1),
                (200, vec![("Link", format!("<{p3_url}>; rel=\"next\""))], p2),
                (200, vec![], p3),
                (
                    200,
                    vec![("Link", format!("<{p2_url_b}>; rel=\"next\""))],
                    p1_partial,
                ),
                (500, vec![], "{}".to_owned()),
            ];
            for (status, headers, body) in responses {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let mut raw = format!(
                    "HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                    body.len()
                );
                for (k, v) in headers {
                    raw.push_str(&format!("{k}: {v}\r\n"));
                }
                raw.push_str("\r\n");
                raw.push_str(&body);
                let _ = sock.write_all(raw.as_bytes()).await;
            }
        });

        let Ok(adapter) = GitHubRestAdapter::for_test_loopback(base) else {
            panic!("adapter failed");
        };
        let Ok(Some(full)) = adapter
            .fetch_all_repos_paginated("conn-1", "", "tok", None)
            .await
        else {
            panic!("expected full inventory");
        };
        assert!(full.complete);
        assert_eq!(full.repos.len(), 235);

        let Ok(Some(partial)) = adapter
            .fetch_all_repos_paginated("conn-1", "", "tok", None)
            .await
        else {
            panic!("expected partial inventory");
        };
        assert!(!partial.complete);
        assert_eq!(partial.repos.len(), 100);
        assert!(partial.partial_error.is_some());
    }

    #[tokio::test]
    async fn t06_peels_uncached_annotated_tags_and_flags_incomplete_on_error() {
        let refs_json = serde_json::to_string(&vec![
            GitRefItem {
                ref_name: "refs/tags/v1.0".to_owned(),
                object: GitRefObject {
                    sha: "tag_sha_1".to_owned(),
                    object_type: "tag".to_owned(),
                },
            },
            GitRefItem {
                ref_name: "refs/tags/v2.0".to_owned(),
                object: GitRefObject {
                    sha: "tag_sha_2".to_owned(),
                    object_type: "tag".to_owned(),
                },
            },
        ])
        .unwrap_or_default();
        let peeled_json = serde_json::to_string(&AnnotatedTagObject {
            object: GitRefObject {
                sha: "commit_1".to_owned(),
                object_type: "commit".to_owned(),
            },
        })
        .unwrap_or_default();

        let Ok(listener) = TcpListener::bind("127.0.0.1:0").await else {
            panic!("bind failed");
        };
        let Ok(addr) = listener.local_addr() else {
            panic!("addr failed");
        };
        let base = format!("http://{addr}");
        tokio::spawn(async move {
            let responses = vec![(200, refs_json), (200, peeled_json), (500, "{}".to_owned())];
            for (status, body) in responses {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let raw = format!(
                    "HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(raw.as_bytes()).await;
            }
        });

        let Ok(adapter) = GitHubRestAdapter::for_test_loopback(base) else {
            panic!("adapter failed");
        };
        let mut cache = HashMap::new();
        let Ok(outcome) = adapter
            .fetch_tag_snapshot("acme", "api", "tok", 1, &mut cache)
            .await
        else {
            panic!("tag snapshot failed");
        };
        assert!(!outcome.complete);
        assert_eq!(outcome.peels_fetched, 1);
        assert_eq!(cache.get("tag_sha_1").map(String::as_str), Some("commit_1"));
    }
}
