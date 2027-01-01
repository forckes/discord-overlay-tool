pub mod auth;
pub mod env;
pub mod ipc;
pub mod protocol;
pub mod worker;

use std::sync::mpsc;
use std::sync::Arc;

use tauri::AppHandle;

use crate::state::AppState;

pub use worker::DiscordRequest;

#[derive(Clone)]
pub struct DiscordHandle {
    tx: mpsc::Sender<DiscordRequest>,
}

impl DiscordHandle {
    pub fn new(tx: mpsc::Sender<DiscordRequest>) -> Self {
        Self { tx }
    }

    pub fn toggle_mute(&self) {
        let _ = self.tx.send(DiscordRequest::ToggleMute);
    }

    pub fn toggle_deafen(&self) {
        let _ = self.tx.send(DiscordRequest::ToggleDeafen);
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(DiscordRequest::Shutdown);
    }
}

pub fn spawn_discord_worker(
    app: AppHandle,
    state: Arc<AppState>,
    rx: mpsc::Receiver<DiscordRequest>,
) {
    worker::spawn(app, state, rx);
}
