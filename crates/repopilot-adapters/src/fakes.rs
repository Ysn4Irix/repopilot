use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use repopilot_app::ports::{ClockPort, KeyringPort, PortError};
use zeroize::Zeroizing;

#[derive(Debug, Clone)]
pub struct SystemClock;

impl ClockPort for SystemClock {
    fn now_utc(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

#[derive(Debug, Clone)]
pub struct FixedClock(pub DateTime<Utc>);

impl ClockPort for FixedClock {
    fn now_utc(&self) -> DateTime<Utc> {
        self.0
    }
}

/// In-memory credential store double for unit tests and session-only fallback.
#[derive(Debug, Default, Clone)]
pub struct MemoryKeyring {
    entries: Arc<Mutex<HashMap<String, Zeroizing<String>>>>,
    fail_with: Option<String>,
}

impl MemoryKeyring {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn failing(reason: impl Into<String>) -> Self {
        Self {
            entries: Arc::new(Mutex::new(HashMap::new())),
            fail_with: Some(reason.into()),
        }
    }
}

impl KeyringPort for MemoryKeyring {
    fn store_secret(&self, handle: &str, secret: &str) -> Result<(), PortError> {
        if let Some(reason) = &self.fail_with {
            return Err(PortError::KeyringUnavailable(reason.clone()));
        }
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| PortError::KeyringUnavailable("lock poisoned".to_owned()))?;
        guard.insert(handle.to_owned(), Zeroizing::new(secret.to_owned()));
        Ok(())
    }

    fn read_secret(&self, handle: &str) -> Result<Option<String>, PortError> {
        if let Some(reason) = &self.fail_with {
            return Err(PortError::KeyringUnavailable(reason.clone()));
        }
        let guard = self
            .entries
            .lock()
            .map_err(|_| PortError::KeyringUnavailable("lock poisoned".to_owned()))?;
        Ok(guard.get(handle).map(|v| v.as_str().to_owned()))
    }

    fn delete_secret(&self, handle: &str) -> Result<(), PortError> {
        if let Some(reason) = &self.fail_with {
            return Err(PortError::KeyringUnavailable(reason.clone()));
        }
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| PortError::KeyringUnavailable("lock poisoned".to_owned()))?;
        guard.remove(handle);
        Ok(())
    }
}
