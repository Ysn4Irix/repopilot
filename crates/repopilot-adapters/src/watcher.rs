use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

pub const DEBOUNCE_WINDOW: Duration = Duration::from_millis(750);

/// Returns true for noisy Git object/log/lock internals that do not represent checkout status edits.
pub fn should_ignore_watch_path(path: &Path) -> bool {
    let normalized = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if normalized.contains("/.git/objects/")
        || normalized.contains("/.git/logs/")
        || normalized.contains("/.git/hooks/")
        || normalized.ends_with(".lock")
    {
        return true;
    }
    false
}

/// Watches checkout directories and emits coalesced checkout IDs after a 750 ms quiet window.
pub struct LocalCheckoutWatcher {
    watcher: RecommendedWatcher,
    watched: HashSet<PathBuf>,
}

impl std::fmt::Debug for LocalCheckoutWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalCheckoutWatcher")
            .field("watched_count", &self.watched.len())
            .finish()
    }
}

impl LocalCheckoutWatcher {
    pub fn start(on_change: mpsc::Sender<PathBuf>) -> Result<Self, String> {
        let (raw_tx, raw_rx) = mpsc::channel::<PathBuf>();
        let watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(event) = res {
                for path in event.paths {
                    if !should_ignore_watch_path(&path) {
                        let _ = raw_tx.send(path);
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;

        std::thread::spawn(move || {
            let mut pending: HashSet<PathBuf> = HashSet::new();
            let mut deadline: Option<Instant> = None;

            loop {
                let wait = deadline
                    .map(|d| d.saturating_duration_since(Instant::now()))
                    .unwrap_or_else(|| Duration::from_secs(3600));
                match raw_rx.recv_timeout(wait) {
                    Ok(path) => {
                        pending.insert(path);
                        deadline = Some(Instant::now() + DEBOUNCE_WINDOW);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if !pending.is_empty() {
                            for p in pending.drain() {
                                let _ = on_change.send(p);
                            }
                        }
                        deadline = None;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        Ok(Self {
            watcher,
            watched: HashSet::new(),
        })
    }

    pub fn sync_paths(&mut self, paths: &[PathBuf]) {
        let desired: HashSet<PathBuf> = paths.iter().cloned().collect();
        let to_remove: Vec<PathBuf> = self.watched.difference(&desired).cloned().collect();
        for path in to_remove {
            let _ = self.watcher.unwatch(&path);
            self.watched.remove(&path);
        }
        for path in desired {
            if !self.watched.contains(&path)
                && path.is_dir()
                && self.watcher.watch(&path, RecursiveMode::Recursive).is_ok()
            {
                self.watched.insert(path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_git_object_internals_and_lock_files() {
        assert!(should_ignore_watch_path(Path::new(
            r"C:\dev\api\.git\objects\ab\cdef"
        )));
        assert!(should_ignore_watch_path(Path::new(
            r"C:\dev\api\.git\logs\HEAD"
        )));
        assert!(should_ignore_watch_path(Path::new(
            r"C:\dev\api\.git\index.lock"
        )));
        assert!(!should_ignore_watch_path(Path::new(
            r"C:\dev\api\src\main.rs"
        )));
        assert!(!should_ignore_watch_path(Path::new(
            r"C:\dev\api\.git\HEAD"
        )));
    }
}
