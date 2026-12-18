use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use url::Url;

/// Redacts registered secrets, auth header values, and embedded URL credentials before logging.
#[derive(Debug, Default, Clone)]
pub struct LogSanitizer {
    secrets: Vec<String>,
}

impl LogSanitizer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_secret(&mut self, secret: &str) {
        let trimmed = secret.trim();
        if !trimmed.is_empty() && !self.secrets.iter().any(|s| s == trimmed) {
            self.secrets.push(trimmed.to_owned());
        }
    }

    pub fn sanitize(&self, input: &str) -> String {
        let mut out = input.to_owned();
        for secret in &self.secrets {
            if !secret.is_empty() {
                out = out.replace(secret, "[REDACTED]");
            }
        }
        redact_bearer_and_basic(&mut out);
        redact_url_userinfo(&mut out);
        out
    }
}

fn redact_bearer_and_basic(text: &mut String) {
    for prefix in ["Bearer ", "bearer ", "token ", "Basic ", "basic "] {
        let mut search_from = 0;
        while let Some(pos) = text[search_from..].find(prefix) {
            let start = search_from + pos + prefix.len();
            let end = text[start..]
                .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',' || c == ';')
                .map_or(text.len(), |offset| start + offset);
            if end > start {
                text.replace_range(start..end, "[REDACTED]");
                search_from = start + "[REDACTED]".len();
            } else {
                search_from = start;
            }
        }
    }
}

fn redact_url_userinfo(text: &mut String) {
    let rewritten: Vec<String> = text
        .split_whitespace()
        .map(|tok| {
            let trimmed = tok.trim_matches(|c: char| c == '"' || c == '\'' || c == ',' || c == ';');
            // Handle prefixes like `url=https://user:pw@host` by locating the scheme directly.
            let candidate = trimmed.find("://").map(|scheme_pos| {
                let prefix = &trimmed[..scheme_pos];
                let start = prefix.rfind(['=', '(', '[']).map_or(0, |idx| idx + 1);
                &trimmed[start..]
            });
            if let Some(raw_url) = candidate
                && let Ok(mut parsed) = Url::parse(raw_url)
                && (!parsed.username().is_empty() || parsed.password().is_some())
            {
                let _ = parsed.set_username("REDACTED");
                let _ = parsed.set_password(None);
                return tok.replace(raw_url, parsed.as_str());
            }
            tok.to_owned()
        })
        .collect();
    *text = rewritten.join(" ");
}

/// Writes sanitized daily diagnostic lines and prunes logs older than retention_days.
#[derive(Debug, Clone)]
pub struct RotatingLogWriter {
    dir: PathBuf,
    retention_days: i64,
}

impl RotatingLogWriter {
    pub fn new(dir: PathBuf, retention_days: i64) -> Self {
        Self {
            dir,
            retention_days,
        }
    }

    pub fn append_line(
        &self,
        sanitizer: &LogSanitizer,
        now: Timestamp,
        line: &str,
    ) -> std::io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let day = TimeZone::UTC.to_datetime(now).date();
        let path = self.dir.join(format!("repopilot-{day}.log"));
        let clean = sanitizer.sanitize(line);
        let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
        writeln!(file, "{now} {clean}")?;
        self.prune_expired(now)?;
        Ok(path)
    }

    /// Reads the newest diagnostic lines across rotating daily logs and re-sanitizes each line (SEC-07).
    pub fn read_recent_sanitized(&self, sanitizer: &LogSanitizer, max_lines: usize) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut log_files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("repopilot-") && n.ends_with(".log"))
            })
            .collect();
        log_files.sort();
        log_files.reverse();

        let mut collected = Vec::new();
        for path in log_files {
            if let Ok(content) = fs::read_to_string(&path) {
                for line in content.lines().rev() {
                    collected.push(sanitizer.sanitize(line));
                    if collected.len() >= max_lines {
                        return collected;
                    }
                }
            }
        }
        collected
    }

    fn prune_expired(&self, now: Timestamp) -> std::io::Result<()> {
        let cutoff = TimeZone::UTC
            .to_datetime(now - SignedDuration::from_hours(self.retention_days * 24))
            .date();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if let Some(date_part) = name_str
                .strip_prefix("repopilot-")
                .and_then(|s| s.strip_suffix(".log"))
                && let Ok(file_date) = date_part.parse::<Date>()
                && file_date < cutoff
            {
                let _ = fs::remove_file(entry.path());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn redacts_tokens_auth_headers_and_url_credentials() {
        let mut sanitizer = LogSanitizer::new();
        let fake_pat = "github_pat_FAKE_M0_TEST_TOKEN_123456";
        sanitizer.register_secret(fake_pat);
        let raw = format!(
            "Authorization: Bearer {fake_pat} url=https://alice:pw@github.com/acme/api.git tok={fake_pat}"
        );
        let out = sanitizer.sanitize(&raw);
        assert!(!out.contains(fake_pat));
        assert!(!out.contains("pw@"));
        assert!(out.contains("[REDACTED]"));
    }

    #[test]
    fn rotates_and_prunes_old_logs() {
        let Ok(tmp) = tempdir() else {
            panic!("tempdir failed");
        };
        let writer = RotatingLogWriter::new(tmp.path().to_path_buf(), 30);
        let old = TimeZone::UTC
            .to_datetime(Timestamp::now() - SignedDuration::from_hours(45 * 24))
            .date();
        let old_path = tmp.path().join(format!("repopilot-{old}.log"));
        assert!(fs::write(&old_path, "old").is_ok());

        let sanitizer = LogSanitizer::new();
        let written = writer.append_line(&sanitizer, Timestamp::now(), "Bearer abcdef123");
        assert!(written.is_ok());
        assert!(!old_path.exists());
    }
}
