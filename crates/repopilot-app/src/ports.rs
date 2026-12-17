use std::path::Path;
use std::sync::atomic::AtomicBool;

use chrono::{DateTime, Utc};
use repopilot_domain::activity::ActivityEvent;
use repopilot_domain::checkout::{AppPreferences, ChangedFile, CheckoutRecord, ScanResult};
use repopilot_domain::push::{OperationRecord, PushPlan};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PortError {
    #[error("credential store unavailable: {0}")]
    KeyringUnavailable(String),
    #[error("storage error: {0}")]
    Storage(String),
    #[error("git error: {0}")]
    Git(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("rejected: {0}")]
    Rejected(String),
}

pub trait ClockPort: Send + Sync {
    fn now_utc(&self) -> DateTime<Utc>;
}

pub trait KeyringPort: Send + Sync {
    fn store_secret(&self, handle: &str, secret: &str) -> Result<(), PortError>;
    fn read_secret(&self, handle: &str) -> Result<Option<String>, PortError>;
    fn delete_secret(&self, handle: &str) -> Result<(), PortError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushPrecheckSnapshot {
    pub connection_id: String,
    pub source_ref: String,
    pub local_tip_oid: String,
    pub destination_url: String,
    pub destination_ref: String,
    pub remote_tip_oid: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportPushResult {
    ServerAccepted,
    ServerRejected { sanitized_reason: String },
    ConnectionLostAfterSend { reason: String },
    NegotiationAborted { reason: String },
}

pub trait PushTransportPort: Send + Sync {
    fn inspect_live_state(&self, plan: &PushPlan) -> Result<PushPrecheckSnapshot, PortError>;
    fn execute_single_branch_push(&self, plan: &PushPlan) -> TransportPushResult;
    fn read_remote_ref_oid(
        &self,
        destination_url: &str,
        destination_ref: &str,
    ) -> Result<Option<String>, PortError>;
}

pub trait OperationStorePort: Send + Sync {
    fn save_operation(&self, record: &OperationRecord) -> Result<(), PortError>;
    fn commit_snapshot_and_events(
        &self,
        snapshot_key: &str,
        snapshot_bytes: &[u8],
        events: &[ActivityEvent],
    ) -> Result<(), PortError>;
}

pub trait LocalScannerPort: Send + Sync {
    fn scan_roots(
        &self,
        roots: &[String],
        exclusions: &[String],
        cancel: &AtomicBool,
    ) -> ScanResult;
    fn inspect_checkout(&self, path: &Path) -> Result<CheckoutRecord, PortError>;
    fn list_changed_files(&self, path: &Path) -> Result<Vec<ChangedFile>, PortError>;
}

pub trait PreferencesStorePort: Send + Sync {
    fn load_preferences(&self) -> Result<AppPreferences, PortError>;
    fn save_preferences(&self, prefs: &AppPreferences) -> Result<(), PortError>;
    fn load_checkouts(&self) -> Result<Vec<CheckoutRecord>, PortError>;
    fn save_checkouts(&self, checkouts: &[CheckoutRecord]) -> Result<(), PortError>;
}
