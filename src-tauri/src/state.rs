use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};

use tauri::{AppHandle, Emitter};

use crate::command_mode::{accessibility_status, CommandModeRuntime, HookManager, HookSignal};
use crate::contract::{
    AccessibilityStatus, CommandAction, CommandActionPayload, CommandModeActivity,
    CommandModeChanged, CommandModeExitReason, CommandModeState, DiscordChannel,
    DiscordConnectionState, DiscordVoiceState, HookStatus, HudVisibilityChanged, OverlaySnapshot,
    OverlayStatus, EVENT_COMMAND_ACTION, EVENT_COMMAND_MODE_ACTIVITY, EVENT_COMMAND_MODE_CHANGED,
    EVENT_DISCORD_VOICE_CHANGED, EVENT_HUD_VISIBILITY_CHANGED, EVENT_OVERLAY_STATUS_CHANGED,
};
use crate::discord::DiscordHandle;
use crate::overlay_window;

#[derive(Debug, Clone)]
struct DiscordStateInternal {
    connection: DiscordConnectionState,
    muted: bool,
    deafened: bool,
    channel: Option<DiscordChannel>,
}

pub struct Publisher {
    revision: u64,
    command_mode: CommandModeState,
    hook_status: HookStatus,
    accessibility: AccessibilityStatus,
    hud_visible: bool,
    discord: DiscordStateInternal,
}

pub struct AppState {
    app: AppHandle,
    publisher: Mutex<Publisher>,
    pub runtime: Arc<CommandModeRuntime>,
    pub hook: Mutex<HookManager>,
    pub hook_tx: mpsc::Sender<HookSignal>,
    pub discord: DiscordHandle,
}

impl AppState {
    pub fn new(
        app: AppHandle,
        runtime: Arc<CommandModeRuntime>,
        hook_tx: mpsc::Sender<HookSignal>,
        discord: DiscordHandle,
    ) -> Arc<Self> {
        let timeout_ms = runtime.timeout_ms();
        Arc::new(Self {
            app,
            publisher: Mutex::new(Publisher {
                revision: 0,
                command_mode: CommandModeState {
                    active: false,
                    timeout_ms,
                    expires_at_ms: None,
                    last_exit_reason: None,
                },
                hook_status: HookStatus::Starting,
                accessibility: accessibility_status(),
                hud_visible: false,
                discord: DiscordStateInternal {
                    connection: DiscordConnectionState::Disconnected {
                        message: "Discord worker not started".to_string(),
                    },
                    muted: false,
                    deafened: false,
                    channel: None,
                },
            }),
            runtime,
            hook: Mutex::new(HookManager::new()),
            hook_tx,
            discord,
        })
    }

    pub fn snapshot(&self) -> OverlaySnapshot {
        let publisher = self
            .publisher
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        OverlaySnapshot {
            revision: publisher.revision,
            command_mode: publisher.command_mode.clone(),
            hook_status: publisher.hook_status.clone(),
            accessibility: publisher.accessibility,
            discord: DiscordVoiceState {
                revision: publisher.revision,
                connection: publisher.discord.connection.clone(),
                muted: publisher.discord.muted,
                deafened: publisher.discord.deafened,
                channel: publisher.discord.channel.clone(),
            },
            hud_visible: publisher.hud_visible,
        }
    }

    pub fn publish_command_mode(
        &self,
        active: bool,
        reason: Option<CommandModeExitReason>,
        expires_at_ms: Option<u64>,
    ) -> CommandModeChanged {
        let mut publisher = self
            .publisher
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        publisher.revision = publisher.revision.wrapping_add(1);
        publisher.command_mode.active = active;
        publisher.command_mode.expires_at_ms = expires_at_ms;
        publisher.command_mode.last_exit_reason = reason;

        let payload = CommandModeChanged {
            revision: publisher.revision,
            active,
            reason,
            timeout_ms: publisher.command_mode.timeout_ms,
            expires_at_ms,
        };
        let _ = self
            .app
            .emit(EVENT_COMMAND_MODE_CHANGED, payload.clone());
        payload
    }

    pub fn publish_activity(&self, expires_at_ms: u64) -> CommandModeActivity {
        let mut publisher = self
            .publisher
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        publisher.revision = publisher.revision.wrapping_add(1);
        publisher.command_mode.expires_at_ms = Some(expires_at_ms);

        let payload = CommandModeActivity {
            revision: publisher.revision,
            expires_at_ms,
            timeout_ms: publisher.command_mode.timeout_ms,
        };
        let _ = self
            .app
            .emit(EVENT_COMMAND_MODE_ACTIVITY, payload.clone());
        payload
    }

    pub fn publish_action(&self, action: CommandAction) -> CommandActionPayload {
        let mut publisher = self
            .publisher
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        publisher.revision = publisher.revision.wrapping_add(1);

        let payload = CommandActionPayload {
            revision: publisher.revision,
            action,
        };
        let _ = self.app.emit(EVENT_COMMAND_ACTION, payload.clone());
        payload
    }

    pub fn publish_status(
        &self,
        hook_status: HookStatus,
        accessibility: AccessibilityStatus,
    ) -> OverlayStatus {
        let mut publisher = self
            .publisher
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        publisher.revision = publisher.revision.wrapping_add(1);
        publisher.hook_status = hook_status.clone();
        publisher.accessibility = accessibility;

        let payload = OverlayStatus {
            revision: publisher.revision,
            hook_status,
            accessibility,
        };
        let _ = self
            .app
            .emit(EVENT_OVERLAY_STATUS_CHANGED, payload.clone());
        payload
    }

    pub fn publish_discord(
        &self,
        connection: DiscordConnectionState,
        muted: bool,
        deafened: bool,
        channel: Option<DiscordChannel>,
    ) -> DiscordVoiceState {
        let mut publisher = self
            .publisher
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        publisher.revision = publisher.revision.wrapping_add(1);
        publisher.discord = DiscordStateInternal {
            connection: connection.clone(),
            muted,
            deafened,
            channel: channel.clone(),
        };

        let payload = DiscordVoiceState {
            revision: publisher.revision,
            connection,
            muted,
            deafened,
            channel,
        };
        let _ = self
            .app
            .emit(EVENT_DISCORD_VOICE_CHANGED, payload.clone());
        payload
    }

    pub fn publish_hud_visibility(&self, visible: bool) -> HudVisibilityChanged {
        let mut publisher = self
            .publisher
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        publisher.revision = publisher.revision.wrapping_add(1);
        publisher.hud_visible = visible;

        let payload = HudVisibilityChanged {
            revision: publisher.revision,
            visible,
        };
        let _ = self
            .app
            .emit(EVENT_HUD_VISIBILITY_CHANGED, payload.clone());
        payload
    }

    pub fn set_hud_visible(&self, visible: bool) -> Result<(), String> {
        let result = overlay_window::set_overlay_visible(&self.app, visible)
            .map_err(|error| error.to_string());
        self.publish_hud_visibility(visible);
        result
    }

    pub fn move_overlay(&self, dx: i32, dy: i32) -> Result<(), String> {
        overlay_window::move_overlay(&self.app, dx, dy).map_err(|error| error.to_string())
    }

    /// Releases Command Mode and stops the hook from swallowing input.
    /// Safe to call multiple times and from the main event loop on exit.
    pub fn shutdown(&self) {
        if self.runtime.deactivate() {
            self.publish_command_mode(false, Some(CommandModeExitReason::Shutdown), None);
        }
        {
            let mut hook = self
                .hook
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            hook.running = false;
        }
        self.discord.shutdown();
        // rdev 0.5.3 has no unlisten API. Deactivating the runtime makes the
        // callback pass events through immediately; process exit tears down
        // the OS hook.
    }
}
