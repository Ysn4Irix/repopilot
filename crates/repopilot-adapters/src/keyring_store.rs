use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use keyring::Entry;
use repopilot_app::ports::{KeyringPort, PortError};
use zeroize::Zeroizing;

pub const KEYRING_SERVICE: &str = "repopilot.desktop";

/// Wraps OS Credential Manager storage; never writes tokens to disk, redb, or logs.
#[derive(Debug, Clone)]
pub struct OsKeyringStore {
    service: String,
}

impl Default for OsKeyringStore {
    fn default() -> Self {
        Self {
            service: KEYRING_SERVICE.to_owned(),
        }
    }
}

impl OsKeyringStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, handle: &str) -> Result<Entry, PortError> {
        Entry::new(&self.service, handle).map_err(|e| PortError::KeyringUnavailable(e.to_string()))
    }
}

impl KeyringPort for OsKeyringStore {
    fn store_secret(&self, handle: &str, secret: &str) -> Result<(), PortError> {
        self.entry(handle)?
            .set_password(secret)
            .map_err(|e| PortError::KeyringUnavailable(e.to_string()))
    }

    fn read_secret(&self, handle: &str) -> Result<Option<String>, PortError> {
        match self.entry(handle)?.get_password() {
            Ok(pw) => Ok(Some(pw)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(PortError::KeyringUnavailable(err.to_string())),
        }
    }

    fn delete_secret(&self, handle: &str) -> Result<(), PortError> {
        match self.entry(handle)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(PortError::KeyringUnavailable(err.to_string())),
        }
    }
}

/// Provides session-only in-memory storage when the OS keyring is locked or unavailable (SEC-02).
#[derive(Default)]
pub struct CredentialBroker {
    persistent: Option<Arc<dyn KeyringPort>>,
    session_only: Mutex<HashMap<String, Zeroizing<String>>>,
}

impl std::fmt::Debug for CredentialBroker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.session_only.lock().map(|g| g.len()).unwrap_or(0);
        f.debug_struct("CredentialBroker")
            .field("has_persistent", &self.persistent.is_some())
            .field("session_only_count", &count)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretPersistence {
    OsKeyring,
    SessionOnly,
}

impl CredentialBroker {
    pub fn with_keyring(persistent: Arc<dyn KeyringPort>) -> Self {
        Self {
            persistent: Some(persistent),
            session_only: Mutex::new(HashMap::new()),
        }
    }

    pub fn store(
        &self,
        handle: &str,
        secret: &str,
        allow_session_fallback: bool,
    ) -> Result<SecretPersistence, PortError> {
        if let Some(store) = &self.persistent {
            match store.store_secret(handle, secret) {
                Ok(()) => {
                    if let Ok(mut guard) = self.session_only.lock() {
                        guard.remove(handle);
                    }
                    return Ok(SecretPersistence::OsKeyring);
                }
                Err(err) if !allow_session_fallback => return Err(err),
                Err(_) => {}
            }
        }
        let mut guard = self
            .session_only
            .lock()
            .map_err(|_| PortError::KeyringUnavailable("session store lock poisoned".to_owned()))?;
        guard.insert(handle.to_owned(), Zeroizing::new(secret.to_owned()));
        Ok(SecretPersistence::SessionOnly)
    }

    pub fn read(&self, handle: &str) -> Result<Option<Zeroizing<String>>, PortError> {
        if let Ok(guard) = self.session_only.lock()
            && let Some(secret) = guard.get(handle)
        {
            return Ok(Some(secret.clone()));
        }
        match &self.persistent {
            Some(store) => store
                .read_secret(handle)
                .map(|opt| opt.map(Zeroizing::new)),
            None => Ok(None),
        }
    }

    pub fn clear(&self, handle: &str) -> Result<(), PortError> {
        if let Ok(mut guard) = self.session_only.lock() {
            guard.remove(handle);
        }
        if let Some(store) = &self.persistent {
            store.delete_secret(handle)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::MemoryKeyring;

    #[test]
    fn falls_back_to_session_only_when_keyring_unavailable() {
        let broker =
            CredentialBroker::with_keyring(Arc::new(MemoryKeyring::failing("vault locked")));
        let refused = broker.store("conn-1", "pat_secret", false);
        assert!(refused.is_err());

        let stored = broker.store("conn-1", "pat_secret", true);
        assert!(matches!(stored, Ok(SecretPersistence::SessionOnly)));

        let read = broker.read("conn-1");
        assert!(matches!(read, Ok(Some(ref v)) if v.as_str() == "pat_secret"));
    }

    #[test]
    fn stores_and_deletes_via_persistent_keyring_mock() {
        let broker = CredentialBroker::with_keyring(Arc::new(MemoryKeyring::new()));
        let stored = broker.store("conn-2", "pat_ok", false);
        assert!(matches!(stored, Ok(SecretPersistence::OsKeyring)));
        assert!(broker.clear("conn-2").is_err() == false);
    }
}
