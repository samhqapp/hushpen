//! A pairing authenticates the relay. The separate sync code is shared only
//! with devices allowed to read the notes and history.

use super::{CONFIG_WRITE, RemoteClient, Secrets, lock};
use crate::{History, MobileError, SyncReport};
use hushpen_core::sync::GroupKey;
use hushpen_remote::sync::RelayClient;
use std::sync::Arc;

impl RemoteClient {
    fn secrets(&self) -> Result<Secrets, MobileError> {
        Secrets::open(&self.data.join("config")).map_err(MobileError::failed)
    }
}

#[uniffi::export]
impl RemoteClient {
    /// Pass None to start a group or enter the code from another device to join.
    /// A second call cannot silently switch an existing group.
    pub fn start_sync(&self, code: Option<String>) -> Result<(), MobileError> {
        let _guard = lock(&CONFIG_WRITE);
        let secrets = self.secrets()?;
        if secrets.sync_key().is_some() {
            return Err(MobileError::invalid(
                "Stop syncing before changing the sync key.",
            ));
        }
        let key = match code {
            Some(code) => GroupKey::parse(&code)
                .ok_or_else(|| MobileError::invalid("Check the sync key and try again."))?,
            None => GroupKey::generate().map_err(MobileError::failed)?,
        };
        secrets
            .set_sync_key(Some(&key))
            .map_err(MobileError::failed)
    }

    /// Only reveal this code when the person asks to copy it to another device.
    pub fn sync_code(&self) -> Result<Option<String>, MobileError> {
        Ok(self.secrets()?.sync_key().map(|key| key.code()))
    }

    /// Remove just the sync key. Local data and paired computers stay in place.
    pub fn stop_sync(&self) -> Result<(), MobileError> {
        let _guard = lock(&CONFIG_WRITE);
        self.secrets()?
            .set_sync_key(None)
            .map_err(MobileError::failed)
    }

    /// Run off the UI thread. Only a saved, authenticated computer can relay pages.
    pub fn sync_with(&self, id: String, history: Arc<History>) -> Result<SyncReport, MobileError> {
        if history.data != self.data {
            return Err(MobileError::invalid(
                "History belongs to a different data folder.",
            ));
        }
        let key = self
            .secrets()?
            .sync_key()
            .ok_or_else(|| MobileError::invalid("Start sync or enter a sync key first."))?;
        let mut relay = RelayClient::open(self.connect(&id)?, &key).map_err(MobileError::failed)?;
        history.run_sync(&key, &mut relay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creating_joining_and_stopping_sync_preserve_the_pairing_identity() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().to_str().unwrap().to_owned();
        let open = || RemoteClient::new(data.clone()).unwrap();
        let first = open();
        let second = open();
        assert!(first.sync_code().unwrap().is_none());
        first.start_sync(None).unwrap();
        let code = open().sync_code().unwrap().unwrap();
        assert!(GroupKey::parse(&code).is_some());
        assert!(second.start_sync(None).is_err());
        assert!(
            second
                .start_sync(Some(GroupKey::generate().unwrap().code()))
                .is_err()
        );
        assert_eq!(first.sync_code().unwrap().as_ref(), Some(&code));
        second.stop_sync().unwrap();
        assert!(first.sync_code().unwrap().is_none());
        assert!(open().sync_code().unwrap().is_none());

        for bad in ["", "12345678", &code[..code.len() - 1]] {
            let error = first.start_sync(Some(bad.into())).unwrap_err();
            assert!(matches!(error, MobileError::InvalidInput { .. }));
            assert!(!error.to_string().contains(&code[..10]));
            assert!(open().sync_code().unwrap().is_none());
        }
        first
            .start_sync(Some(code.to_lowercase().replace('-', " ")))
            .unwrap();
        assert_eq!(open().sync_code().unwrap(), Some(code));
        assert_eq!(open().identity.public(), first.identity.public());
    }

    #[test]
    fn sync_requires_opt_in_matching_history_and_a_saved_computer() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().to_str().unwrap().to_owned();
        let remote = RemoteClient::new(data.clone()).unwrap();
        let local = History::new(data).unwrap();
        let other = History::new(folder.path().join("other").to_str().unwrap().into()).unwrap();
        let problem = |history| {
            remote
                .sync_with("unknown".into(), history)
                .unwrap_err()
                .to_string()
        };
        assert!(problem(local.clone()).contains("sync key"));
        remote.start_sync(None).unwrap();
        assert!(problem(other).contains("different data folder"));
        assert!(problem(local.clone()).contains("not found"));
        remote.stop_sync().unwrap();
        assert!(problem(local).contains("sync key"));
    }
}
