pub mod accessibility;
pub mod controller;
pub mod hook;
pub mod keymap;
pub mod machine;
pub mod runtime;
pub mod screenshare;

use std::sync::{Arc, PoisonError};

use crate::contract::{AccessibilityStatus, HookStatus};
use crate::state::AppState;

pub use accessibility::accessibility_status;
pub use controller::spawn_controller;
pub use hook::{spawn_hook, HookContextFlags, HookManager, HookShared, HookSignal};
pub use keymap::Keymap;
pub use runtime::CommandModeRuntime;
pub use screenshare::trigger_screen_share;

/// Starts the global grab hook if it is not already running.
///
/// On macOS the Accessibility permission is checked first; when denied the
/// hook is not spawned and the status becomes `PermissionDenied`.
pub fn ensure_hook_started(state: &Arc<AppState>) -> HookStatus {
    {
        let hook = state
            .hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if hook.running {
            return hook.status.clone();
        }
    }

    let accessibility = accessibility_status();
    if accessibility == AccessibilityStatus::Denied {
        {
            let mut hook = state
                .hook
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if hook.running {
                return hook.status.clone();
            }
            hook.status = HookStatus::PermissionDenied;
            hook.running = false;
        }
        state.publish_status(HookStatus::PermissionDenied, accessibility);
        return HookStatus::PermissionDenied;
    }

    let _handle = spawn_hook(
        state.runtime.clone(),
        state.hook_tx.clone(),
        state.hook_shared.clone(),
    );

    {
        let mut hook = state
            .hook
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        hook.running = true;
        hook.status = HookStatus::Running;
    }

    state.publish_status(HookStatus::Running, accessibility);
    HookStatus::Running
}
