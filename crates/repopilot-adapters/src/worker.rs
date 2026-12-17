use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use repopilot_app::commands::{AppCommand, AppEvent};
use repopilot_app::inventory::{apply_user_flags, merge_scan_results, relocate_checkout};
use repopilot_app::ports::{LocalScannerPort, PreferencesStorePort};
use repopilot_domain::checkout::{AppPreferences, CheckoutRecord, canonical_checkout_key};

use crate::redb_store::RedbStore;
use crate::scanner::Git2LocalScanner;
use crate::watcher::LocalCheckoutWatcher;

const ACTIVE_FALLBACK_INTERVAL: Duration = Duration::from_secs(30);
const INACTIVE_FALLBACK_INTERVAL: Duration = Duration::from_secs(300);

/// Returns the per-user local cache path (`%LOCALAPPDATA%\RepoPilot\cache.redb` on Windows).
pub fn default_cache_path() -> PathBuf {
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local_app_data)
            .join("RepoPilot")
            .join("cache.redb");
    }
    PathBuf::from("repopilot-cache.redb")
}

/// Spawns the background local-inventory worker so Git and redb I/O never block the UI thread.
pub fn spawn_local_worker(
    db_path: PathBuf,
    on_repaint: Arc<dyn Fn() + Send + Sync>,
) -> (mpsc::Sender<AppCommand>, mpsc::Receiver<AppEvent>) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<AppCommand>();
    let (evt_tx, evt_rx) = mpsc::channel::<AppEvent>();
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let cancel_for_thread = cancel_flag.clone();

    std::thread::spawn(move || {
        let store = match RedbStore::open(&db_path) {
            Ok(s) => s,
            Err(err) => {
                emit(
                    &evt_tx,
                    &on_repaint,
                    AppEvent::Error(format!(
                        "Unable to open local cache at {}: {err}",
                        db_path.display()
                    )),
                );
                return;
            }
        };

        let scanner = Git2LocalScanner::new();
        let (watch_tx, watch_rx) = mpsc::channel::<PathBuf>();
        let mut watcher = LocalCheckoutWatcher::start(watch_tx).ok();

        let mut prefs = store.load_preferences().unwrap_or_default();
        let mut checkouts = store.load_checkouts().unwrap_or_default();
        apply_user_flags(&mut checkouts, &prefs);
        sync_watcher(&mut watcher, &checkouts);

        let mut active_checkout_id: Option<String> = None;
        let mut last_active_check = Instant::now();
        let mut last_inactive_check = Instant::now();

        loop {
            while let Ok(changed_path) = watch_rx.try_recv() {
                let target_pair = match_checkout_for_path(&checkouts, &changed_path)
                    .map(|t| (t.checkout_id.0.clone(), t.canonical_path.clone()));
                if let Some((target_id, target_path)) = target_pair {
                    refresh_single(
                        &scanner,
                        &store,
                        &mut checkouts,
                        &prefs,
                        &target_id,
                        &target_path,
                        &evt_tx,
                        &on_repaint,
                    );
                }
            }

            match cmd_rx.recv_timeout(Duration::from_millis(250)) {
                Ok(cmd) => match cmd {
                    AppCommand::Shutdown => break,
                    AppCommand::CancelScan => {
                        cancel_for_thread.store(true, Ordering::Relaxed);
                    }
                    AppCommand::LoadCached => {
                        emit(
                            &evt_tx,
                            &on_repaint,
                            AppEvent::CacheLoaded {
                                prefs: prefs.clone(),
                                checkouts: checkouts.clone(),
                            },
                        );
                    }
                    AppCommand::SavePreferences(next_prefs) => {
                        prefs = next_prefs;
                        apply_user_flags(&mut checkouts, &prefs);
                        if let Err(err) = store.save_preferences(&prefs) {
                            emit(
                                &evt_tx,
                                &on_repaint,
                                AppEvent::Error(format!("Failed to save preferences: {err}")),
                            );
                        }
                        let _ = store.save_checkouts(&checkouts);
                    }
                    AppCommand::SetActiveCheckout { checkout_id } => {
                        active_checkout_id = checkout_id;
                    }
                    AppCommand::ScanRoots { roots, exclusions } => {
                        cancel_for_thread.store(false, Ordering::Relaxed);
                        prefs.roots = roots.clone();
                        prefs.exclusions = exclusions.clone();
                        let _ = store.save_preferences(&prefs);

                        emit(&evt_tx, &on_repaint, AppEvent::ScanStarted);
                        let res = scanner.scan_roots(&roots, &exclusions, &cancel_for_thread);
                        let errors = res.errors.clone();
                        let skipped_cycles = res.skipped_cycles;
                        let canceled = res.canceled;
                        checkouts = merge_scan_results(&checkouts, res, &prefs);
                        let _ = store.save_checkouts(&checkouts);
                        sync_watcher(&mut watcher, &checkouts);

                        emit(
                            &evt_tx,
                            &on_repaint,
                            AppEvent::ScanFinished {
                                checkouts: checkouts.clone(),
                                errors,
                                skipped_cycles,
                                canceled,
                            },
                        );
                    }
                    AppCommand::RefreshAll => {
                        cancel_for_thread.store(false, Ordering::Relaxed);
                        emit(&evt_tx, &on_repaint, AppEvent::ScanStarted);
                        let res =
                            scanner.scan_roots(&prefs.roots, &prefs.exclusions, &cancel_for_thread);
                        let errors = res.errors.clone();
                        let skipped_cycles = res.skipped_cycles;
                        let canceled = res.canceled;
                        checkouts = merge_scan_results(&checkouts, res, &prefs);
                        let _ = store.save_checkouts(&checkouts);
                        sync_watcher(&mut watcher, &checkouts);
                        emit(
                            &evt_tx,
                            &on_repaint,
                            AppEvent::ScanFinished {
                                checkouts: checkouts.clone(),
                                errors,
                                skipped_cycles,
                                canceled,
                            },
                        );
                    }
                    AppCommand::RefreshCheckout { checkout_id, path } => {
                        refresh_single(
                            &scanner,
                            &store,
                            &mut checkouts,
                            &prefs,
                            &checkout_id,
                            &path,
                            &evt_tx,
                            &on_repaint,
                        );
                    }
                    AppCommand::LoadChanges { checkout_id, path } => {
                        match scanner.list_changed_files(Path::new(&path)) {
                            Ok(files) => emit(
                                &evt_tx,
                                &on_repaint,
                                AppEvent::ChangesLoaded { checkout_id, files },
                            ),
                            Err(err) => emit(
                                &evt_tx,
                                &on_repaint,
                                AppEvent::Error(format!("Failed to list changes: {err}")),
                            ),
                        }
                    }
                    AppCommand::RelocateCheckout { old_id, new_path } => {
                        match scanner.inspect_checkout(Path::new(&new_path)) {
                            Ok(new_rec) => {
                                relocate_checkout(
                                    &mut checkouts,
                                    &mut prefs,
                                    &old_id,
                                    new_rec.clone(),
                                );
                                let _ = store.save_preferences(&prefs);
                                let _ = store.save_checkouts(&checkouts);
                                sync_watcher(&mut watcher, &checkouts);
                                emit(
                                    &evt_tx,
                                    &on_repaint,
                                    AppEvent::Relocated {
                                        old_id,
                                        new_checkout: new_rec,
                                    },
                                );
                            }
                            Err(err) => emit(
                                &evt_tx,
                                &on_repaint,
                                AppEvent::Error(format!("Cannot relocate checkout: {err}")),
                            ),
                        }
                    }
                },
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if last_active_check.elapsed() >= ACTIVE_FALLBACK_INTERVAL
                        && let Some(active_id) = active_checkout_id.clone()
                        && let Some(rec) = checkouts
                            .iter()
                            .find(|r| r.checkout_id.0 == active_id && !r.is_missing)
                            .cloned()
                    {
                        refresh_single(
                            &scanner,
                            &store,
                            &mut checkouts,
                            &prefs,
                            &rec.checkout_id.0,
                            &rec.canonical_path,
                            &evt_tx,
                            &on_repaint,
                        );
                        last_active_check = Instant::now();
                    }

                    if last_inactive_check.elapsed() >= INACTIVE_FALLBACK_INTERVAL {
                        let inactive: Vec<(String, String)> = checkouts
                            .iter()
                            .filter(|r| !r.is_missing)
                            .filter(|r| {
                                Some(r.checkout_id.0.as_str()) != active_checkout_id.as_deref()
                            })
                            .map(|r| (r.checkout_id.0.clone(), r.canonical_path.clone()))
                            .collect();
                        for (id, path) in inactive {
                            refresh_single(
                                &scanner,
                                &store,
                                &mut checkouts,
                                &prefs,
                                &id,
                                &path,
                                &evt_tx,
                                &on_repaint,
                            );
                        }
                        last_inactive_check = Instant::now();
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });

    (cmd_tx, evt_rx)
}

fn emit(
    evt_tx: &mpsc::Sender<AppEvent>,
    on_repaint: &Arc<dyn Fn() + Send + Sync>,
    event: AppEvent,
) {
    if evt_tx.send(event).is_ok() {
        on_repaint();
    }
}

fn sync_watcher(watcher: &mut Option<LocalCheckoutWatcher>, checkouts: &[CheckoutRecord]) {
    if let Some(w) = watcher.as_mut() {
        let paths: Vec<PathBuf> = checkouts
            .iter()
            .filter(|r| !r.is_missing && r.kind.is_supported_for_local_status())
            .map(|r| PathBuf::from(&r.canonical_path))
            .collect();
        w.sync_paths(&paths);
    }
}

fn match_checkout_for_path<'a>(
    checkouts: &'a [CheckoutRecord],
    changed_path: &Path,
) -> Option<&'a CheckoutRecord> {
    let changed_key = canonical_checkout_key(&changed_path.to_string_lossy());
    checkouts
        .iter()
        .filter(|r| !r.is_missing)
        .filter(|r| {
            changed_key == r.checkout_id.0
                || changed_key.starts_with(&format!("{}\\", r.checkout_id.0))
                || changed_key.starts_with(&format!("{}/", r.checkout_id.0))
        })
        .max_by_key(|r| r.checkout_id.0.len())
}

#[allow(clippy::too_many_arguments)]
fn refresh_single(
    scanner: &Git2LocalScanner,
    store: &RedbStore,
    checkouts: &mut [CheckoutRecord],
    prefs: &AppPreferences,
    checkout_id: &str,
    path: &str,
    evt_tx: &mpsc::Sender<AppEvent>,
    on_repaint: &Arc<dyn Fn() + Send + Sync>,
) {
    if !Path::new(path).exists() {
        if let Some(row) = checkouts
            .iter_mut()
            .find(|r| r.checkout_id.0 == checkout_id)
        {
            row.is_missing = true;
        }
        let _ = store.save_checkouts(checkouts);
        emit(
            evt_tx,
            on_repaint,
            AppEvent::CheckoutMissing {
                checkout_id: checkout_id.to_owned(),
            },
        );
        return;
    }

    match scanner.inspect_checkout(Path::new(path)) {
        Ok(mut updated) => {
            if let Some(row) = checkouts
                .iter_mut()
                .find(|r| r.checkout_id.0 == checkout_id)
            {
                updated.is_favorite = prefs.favorite_ids.iter().any(|id| id == checkout_id);
                updated.is_hidden = prefs.hidden_ids.iter().any(|id| id == checkout_id);
                *row = updated.clone();
            }
            let _ = store.save_checkouts(checkouts);
            emit(
                evt_tx,
                on_repaint,
                AppEvent::CheckoutUpdated { checkout: updated },
            );
        }
        Err(err) => {
            emit(
                evt_tx,
                on_repaint,
                AppEvent::Error(format!("Refresh failed for {path}: {err}")),
            );
        }
    }
}
