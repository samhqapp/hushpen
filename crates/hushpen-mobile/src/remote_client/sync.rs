//! A pairing authenticates the relay. The separate sync code is shared only
//! with devices allowed to read the notes and history.

use super::{CONFIG_WRITE, RemoteClient, Secrets, lock};
use crate::{History, MobileError, SyncReport};
use hushpen_core::sync::GroupKey;
use hushpen_core::sync::relay::Failure;
use hushpen_remote::sync::RelayClient;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SyncPhase {
    Off,
    Ready,
    ChooseComputer,
    Running,
    Synced,
    Partial,
    Offline,
    UpdateRequired,
    Full,
    LocalError,
}

/// Current session only. The database retains progress across app launches.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SyncStatus {
    pub phase: SyncPhase,
    pub text: String,
    pub can_retry: bool,
    pub report: Option<SyncReport>,
}

impl SyncStatus {
    fn new(phase: SyncPhase) -> Self {
        use SyncPhase::*;
        let text = match phase {
            Off => "Sync is off",
            Ready => "Ready to sync",
            ChooseComputer => "Choose a paired computer",
            Running => "Syncing…",
            Synced => "Synced",
            Partial => "Some changes could not sync. Try again.",
            Offline => "Could not sync with the computer. Try again.",
            UpdateRequired => "Update Hushpen on the computer.",
            Full => "Free up space on the computer.",
            LocalError => "Could not read or save changes on this device. Try again.",
        };
        Self {
            phase,
            text: text.into(),
            can_retry: matches!(phase, Partial | Offline | LocalError),
            report: None,
        }
    }

    fn finished(result: &Result<SyncReport, Failure>) -> Self {
        let phase = match result {
            Ok(report) if report.rejected > 0 => SyncPhase::Partial,
            Ok(_) => SyncPhase::Synced,
            Err(Failure::Local(_)) => SyncPhase::LocalError,
            Err(Failure::Relay(_)) => SyncPhase::Offline,
            Err(Failure::Outdated) => SyncPhase::UpdateRequired,
            Err(Failure::Full) => SyncPhase::Full,
        };
        Self {
            report: result.as_ref().ok().cloned(),
            ..Self::new(phase)
        }
    }
}

// Two screens may have independent clients for the same database.
pub(super) fn shared_status(data: &Path) -> Arc<Mutex<SyncStatus>> {
    static CLIENTS: Mutex<Vec<(PathBuf, Weak<Mutex<SyncStatus>>)>> = Mutex::new(Vec::new());
    let mut clients = lock(&CLIENTS);
    clients.retain(|(_, status)| status.strong_count() > 0);
    if let Some(status) = clients
        .iter()
        .find(|(path, _)| path == data)
        .and_then(|(_, status)| status.upgrade())
    {
        return status;
    }
    let status = Arc::new(Mutex::new(SyncStatus::new(SyncPhase::Ready)));
    clients.push((data.to_owned(), Arc::downgrade(&status)));
    status
}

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
            .map_err(MobileError::failed)?;
        *lock(&self.sync) = SyncStatus::new(SyncPhase::Ready);
        Ok(())
    }

    /// Only reveal this code when the person asks to copy it to another device.
    pub fn sync_code(&self) -> Result<Option<String>, MobileError> {
        Ok(self.secrets()?.sync_key().map(|key| key.code()))
    }

    /// Remove just the sync key. Local data and paired computers stay in place.
    pub fn stop_sync(&self) -> Result<(), MobileError> {
        let _guard = lock(&CONFIG_WRITE);
        if lock(&self.sync).phase == SyncPhase::Running {
            return Err(MobileError::invalid("Wait for sync to finish."));
        }
        self.secrets()?
            .set_sync_key(None)
            .map_err(MobileError::failed)?;
        *lock(&self.sync) = SyncStatus::new(SyncPhase::Off);
        Ok(())
    }

    /// Read from any screen, including while a background round is running.
    pub fn sync_status(&self) -> Result<SyncStatus, MobileError> {
        let _guard = lock(&CONFIG_WRITE);
        if self.secrets()?.sync_key().is_none() {
            return Ok(SyncStatus::new(SyncPhase::Off));
        }
        Ok(lock(&self.sync).clone())
    }

    /// Sync Now and Retry both use this path. Run off the UI thread. With no
    /// selection, automatically use the sole paired computer. Never guess among several.
    pub fn sync_now(
        &self,
        history: Arc<History>,
        computer: Option<String>,
    ) -> Result<SyncStatus, MobileError> {
        let id = computer.or_else(|| match lock(&self.saved).as_slice() {
            [only] => Some(only.id()),
            _ => None,
        });
        self.attempt(id.as_deref(), history)
    }

    /// Run off the UI thread. Only a saved, authenticated computer can relay pages.
    pub fn sync_with(&self, id: String, history: Arc<History>) -> Result<SyncReport, MobileError> {
        let status = self.attempt(Some(&id), history)?;
        status.report.ok_or_else(|| match status.phase {
            SyncPhase::ChooseComputer => MobileError::invalid("the computer was not found"),
            SyncPhase::Off => MobileError::invalid("Start sync or enter a sync key first."),
            SyncPhase::Running => MobileError::invalid("Sync is already running."),
            _ => MobileError::failed(status.text),
        })
    }
}

impl RemoteClient {
    fn attempt(&self, id: Option<&str>, history: Arc<History>) -> Result<SyncStatus, MobileError> {
        if history.data != self.data {
            return Err(MobileError::invalid(
                "History belongs to a different data folder.",
            ));
        }
        let key = {
            let _guard = lock(&CONFIG_WRITE);
            let Some(key) = self.secrets()?.sync_key() else {
                return Ok(SyncStatus::new(SyncPhase::Off));
            };
            let mut status = lock(&self.sync);
            if status.phase == SyncPhase::Running {
                return Ok(status.clone());
            }
            *status = SyncStatus::new(SyncPhase::Running);
            key
        };
        let status = match id.map(|id| self.connect(id)) {
            Some(Ok(stream)) => SyncStatus::finished(
                &RelayClient::open(stream, &key)
                    .and_then(|mut relay| history.run_sync(&key, &mut relay)),
            ),
            Some(Err(MobileError::Failed { .. })) => SyncStatus::new(SyncPhase::Offline),
            _ => SyncStatus::new(SyncPhase::ChooseComputer),
        };
        *lock(&self.sync) = status.clone();
        Ok(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_offer_specific_actions_without_exposing_details() {
        for (error, phase, retry) in [
            (
                Failure::Local("private path".into()),
                SyncPhase::LocalError,
                true,
            ),
            (
                Failure::Relay("private address".into()),
                SyncPhase::Offline,
                true,
            ),
            (Failure::Outdated, SyncPhase::UpdateRequired, false),
            (Failure::Full, SyncPhase::Full, false),
        ] {
            let status = SyncStatus::finished(&Err(error));
            assert_eq!((status.phase, status.can_retry), (phase, retry));
            assert!(!status.text.contains("private"));
            assert!(status.report.is_none());
        }
    }

    #[test]
    fn two_screens_share_one_round_and_never_guess_the_computer() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().to_str().unwrap().to_owned();
        let first = RemoteClient::new(data.clone()).unwrap();
        let second = RemoteClient::new(data.clone()).unwrap();
        let history = History::new(data).unwrap();
        let tap = || second.sync_now(history.clone(), None).unwrap().phase;
        assert_eq!(tap(), SyncPhase::Off);
        first.start_sync(None).unwrap();
        assert_eq!(second.sync_status().unwrap().phase, SyncPhase::Ready);
        assert_eq!(tap(), SyncPhase::ChooseComputer);
        *lock(&second.saved) = [1, 2]
            .map(|byte| super::super::Saved {
                name: "Desktop".into(),
                address: "127.0.0.1:1".into(),
                key: [byte; 32],
            })
            .into();
        assert_eq!(tap(), SyncPhase::ChooseComputer);
        *lock(&first.sync) = SyncStatus::new(SyncPhase::Running);
        assert_eq!(tap(), SyncPhase::Running);
        assert!(second.stop_sync().is_err());
        assert_eq!(first.sync_status().unwrap().phase, SyncPhase::Running);
        *lock(&first.sync) = SyncStatus::new(SyncPhase::Synced);
        second.stop_sync().unwrap();
        assert_eq!(first.sync_status().unwrap().phase, SyncPhase::Off);
    }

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
