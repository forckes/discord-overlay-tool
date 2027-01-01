pub mod auth;
pub mod env;
pub mod ipc;
pub mod messages;
pub mod protocol;
pub mod send;
pub mod worker;

use std::sync::mpsc;
use std::sync::Arc;

use tauri::AppHandle;

use crate::state::AppState;

pub use send::SendMessageRequest;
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

    pub fn join_channel(&self, channel_id: String) {
        let _ = self
            .tx
            .send(DiscordRequest::JoinChannel { channel_id });
    }

    pub fn leave_voice_channel(&self) {
        let _ = self.tx.send(DiscordRequest::LeaveVoiceChannel);
    }

    pub fn refresh_channels(&self, channel_ids: Vec<String>) {
        let _ = self
            .tx
            .send(DiscordRequest::RefreshChannels { channel_ids });
    }

    pub fn sync_guild_channels(&self, guild_id: String) {
        let _ = self
            .tx
            .send(DiscordRequest::SyncGuildChannels { guild_id });
    }

    pub fn send_message(&self, request: SendMessageRequest) {
        let _ = self.tx.send(DiscordRequest::SendMessage(request));
    }

    pub fn subscribe_channel(&self, channel_id: String) {
        let _ = self
            .tx
            .send(DiscordRequest::SubscribeChannel { channel_id });
    }

    pub fn unsubscribe_channel(&self, channel_id: String) {
        let _ = self
            .tx
            .send(DiscordRequest::UnsubscribeChannel { channel_id });
    }

    pub fn request_reauth(&self) {
        let _ = self.tx.send(DiscordRequest::RequestReauth);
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
