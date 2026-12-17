use std::collections::HashMap;
use std::time::Duration;

use repopilot_app::ports::PortError;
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
pub struct GitHubRepoSummary {
    pub id: u64,
    pub full_name: String,
    pub default_branch: String,
    pub archived: bool,
    pub private: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GitRefItem {
    #[serde(rename = "ref")]
    pub ref_name: String,
    pub object: GitRefObject,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GitRefObject {
    pub sha: String,
    #[serde(rename = "type")]
    pub object_type: String,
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
    fn for_test_loopback(base_url: String) -> Result<Self, PortError> {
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

    pub async fn fetch_repos_page(
        &self,
        page_url: Option<&str>,
        token: &str,
        etag: Option<&str>,
    ) -> Result<ConditionalFetch<Vec<GitHubRepoSummary>>, PortError> {
        let default_url = format!("{}/user/repos?per_page=100", self.base_url);
        let target = self.validate_origin(page_url.unwrap_or(&default_url))?;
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
        let body: Vec<GitHubRepoSummary> = resp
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
        }])
        .unwrap_or_default();

        // Reserve port first via server returning 200 -> 304 -> 302 -> 429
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
}
