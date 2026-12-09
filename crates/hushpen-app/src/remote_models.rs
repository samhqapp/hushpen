//! Manages the models of a paired server (D-59): list, download, delete, load, unload, and
//! Load before you speak. Each request is one connection and runs off the UI thread.

use crate::remote_jobs::{self, Router};
use crate::storage::Storage;
use hushpen_core::remote::manage::{ModelsReply, ModelsRequest};
use hushpen_remote::Identity;
use hushpen_store::settings::RemoteDevice;
use std::io;
use std::sync::Arc;

/// What a worker thread needs to reach one server.
pub struct Server {
    router: Arc<Router>,
    identity: Identity,
    pub device: RemoteDevice,
}

impl Server {
    /// The server `id` as the settings name it, on the UI thread.
    pub fn of(storage: &Storage, id: &str) -> Result<Self, String> {
        let device = storage
            .settings
            .remote()
            .devices
            .into_iter()
            .find(|device| device.device.id == id)
            .ok_or_else(|| "This device is no longer paired.".to_owned())?;
        let identity = remote_jobs::identity(&storage.secrets)
            .map_err(|_| "The device key could not be read.".to_owned())?;
        Ok(Self {
            router: Arc::clone(&storage.remote),
            identity,
            device,
        })
    }

    /// Sends one request and waits for the answer. A failure says what went wrong in words.
    pub fn call(&self, request: &ModelsRequest) -> Result<ModelsReply, String> {
        let name = &self.device.device.name;
        let stream = self
            .router
            .connect(&self.identity, &self.device)
            .map_err(|_| format!("{name} did not answer"))?;
        match hushpen_remote::models_call(stream, request) {
            Ok(ModelsReply::Failed { detail }) => Err(detail),
            Ok(reply) => Ok(reply),
            Err(error) if error.kind() == io::ErrorKind::Unsupported => Err(format!(
                "{name} runs an older Hushpen. Update it to manage its models."
            )),
            Err(_) => Err(format!("{name} stopped answering")),
        }
    }
}
