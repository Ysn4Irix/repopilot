use repopilot_domain::checkout::{AppPreferences, ChangedFile, CheckoutRecord, ScanError};

#[derive(Debug, Clone)]
pub enum AppCommand {
    LoadCached,
    ScanRoots {
        roots: Vec<String>,
        exclusions: Vec<String>,
    },
    RefreshAll,
    RefreshCheckout {
        checkout_id: String,
        path: String,
    },
    LoadChanges {
        checkout_id: String,
        path: String,
    },
    RelocateCheckout {
        old_id: String,
        new_path: String,
    },
    SetActiveCheckout {
        checkout_id: Option<String>,
    },
    SavePreferences(AppPreferences),
    CancelScan,
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    CacheLoaded {
        prefs: AppPreferences,
        checkouts: Vec<CheckoutRecord>,
    },
    ScanStarted,
    ScanFinished {
        checkouts: Vec<CheckoutRecord>,
        errors: Vec<ScanError>,
        skipped_cycles: usize,
        canceled: bool,
    },
    CheckoutUpdated {
        checkout: CheckoutRecord,
    },
    CheckoutMissing {
        checkout_id: String,
    },
    ChangesLoaded {
        checkout_id: String,
        files: Vec<ChangedFile>,
    },
    Relocated {
        old_id: String,
        new_checkout: CheckoutRecord,
    },
    StatusNotice(String),
    Error(String),
}
