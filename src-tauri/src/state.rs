use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};

use tauri::{AppHandle, Emitter};

use crate::command_mode::{accessibility_status, CommandModeRuntime, HookManager, HookSignal};
use crate::contract::{
    AccessibilityStatus, CommandAction, CommandActionPayload, CommandModeActivity,
    CommandModeChanged, CommandModeExitReason, CommandModeState, HookStatus, OverlaySnapshot,
    OverlayStatus, EVENT_COMMAND_ACTION, EVENT_COMMAND_MODE_ACTIVITY, EVENT_COMMAND_MODE_CHANGED,
    EVENT_OVERLAY_STATUS_CHANGED,
};

pub struct Publisher {
    revision: u64,
    command_mode: CommandModeState,
    hook_status: HookStatus,
    accessibility: AccessibilityStatus,
}

pub struct AppState {
    app: AppHandle,
    publisher: Mutex<Publisher>,
    pub runtime: Arc<CommandModeRuntime>,
    pub hook: Mutex<HookManager>,
    pub hook_tx: mpsc::Sender<HookSignal>,
}

impl AppState {
    pub fn new(
        app: AppHandle,
        runtime: Arc<CommandModeRuntime>,
        hook_tx: mpsc::Sender<HookSignal>,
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
            }),
            runtime,
            hook: Mutex::new(HookManager::new()),
            hook_tx,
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
        // rdev 0.5.3 has no unlisten API. Deactivating the runtime makes the
        // callback pass events through immediately; process exit tears down
        // the OS hook.
    }
}
