use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use crate::contract::{
    AccessibilityStatus, CommandModeExitReason, HookStatus,
};
use crate::state::AppState;

use super::accessibility::accessibility_status;
use super::ensure_hook_started;
use super::hook::HookSignal;

const POLL_INTERVAL: Duration = Duration::from_millis(25);
const ACCESSIBILITY_RECHECK_INTERVAL: Duration = Duration::from_secs(2);

pub fn spawn_controller(state: Arc<AppState>, rx: Receiver<HookSignal>) {
    let spawn_result = std::thread::Builder::new()
        .name("command-mode-controller".to_string())
        .spawn(move || controller_loop(state, rx));

    if let Err(error) = spawn_result {
        eprintln!("[command-mode] failed to spawn controller thread: {error}");
    }
}

fn controller_loop(state: Arc<AppState>, rx: Receiver<HookSignal>) {
    let mut last_accessibility_check = Instant::now();

    loop {
        match rx.recv_timeout(POLL_INTERVAL) {
            Ok(signal) => handle_signal(&state, signal),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        if state.runtime.expire_if_due() {
            state.publish_command_mode(
                false,
                Some(CommandModeExitReason::Timeout),
                None,
            );
        }

        if last_accessibility_check.elapsed() >= ACCESSIBILITY_RECHECK_INTERVAL {
            last_accessibility_check = Instant::now();
            let needs_retry = {
                let hook = state
                    .hook
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                matches!(hook.status, HookStatus::PermissionDenied) && !hook.running
            };
            if needs_retry
                && accessibility_status() == AccessibilityStatus::Granted
            {
                let _ = ensure_hook_started(&state);
            }
        }
    }
}

fn handle_signal(state: &Arc<AppState>, signal: HookSignal) {
    match signal {
        HookSignal::Entered { expires_at_ms } => {
            state.publish_command_mode(true, None, Some(expires_at_ms));
        }
        HookSignal::Activity { expires_at_ms } => {
            state.publish_activity(expires_at_ms);
        }
        HookSignal::Exited { reason } => {
            state.publish_command_mode(false, Some(reason), None);
        }
        HookSignal::Action(action) => {
            eprintln!("[command-mode] action: {action:?}");
            state.publish_action(action);
        }
        HookSignal::HookFailed(message) => {
            {
                let mut hook = state
                    .hook
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                hook.running = false;
                hook.status = HookStatus::Failed {
                    message: message.clone(),
                };
            }
            if state.runtime.deactivate() {
                state.publish_command_mode(
                    false,
                    Some(CommandModeExitReason::HookDisabled),
                    None,
                );
            }
            let accessibility = accessibility_status();
            state.publish_status(HookStatus::Failed { message }, accessibility);
        }
        HookSignal::PermissionDenied => {
            {
                let mut hook = state
                    .hook
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                hook.running = false;
                hook.status = HookStatus::PermissionDenied;
            }
            if state.runtime.deactivate() {
                state.publish_command_mode(
                    false,
                    Some(CommandModeExitReason::HookDisabled),
                    None,
                );
            }
            state.publish_status(
                HookStatus::PermissionDenied,
                AccessibilityStatus::Denied,
            );
        }
    }
}
