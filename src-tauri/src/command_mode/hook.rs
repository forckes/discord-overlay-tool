use std::any::Any;
use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;

use rdev::{Event, EventType, Key};

use crate::contract::{AccessibilityStatus, CommandAction, CommandModeExitReason, HookStatus};

use super::accessibility::accessibility_status;
use super::machine::HookMachine;
use super::runtime::CommandModeRuntime;

pub enum HookSignal {
    Entered {
        expires_at_ms: u64,
    },
    Activity {
        expires_at_ms: u64,
    },
    Exited {
        reason: CommandModeExitReason,
    },
    Action(CommandAction),
    ToggleHud,
    HookFailed(String),
    PermissionDenied,
}

/// Detached marker returned by `spawn_hook`; `rdev::grab` blocks on its own thread.
pub struct HookHandle {
    _private: (),
}

pub struct HookManager {
    pub status: HookStatus,
    pub running: bool,
}

impl HookManager {
    pub fn new() -> Self {
        Self {
            status: HookStatus::Starting,
            running: false,
        }
    }
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "command-mode hook panicked".to_string()
    }
}

fn process_key_event(
    event: Event,
    key: Key,
    is_press: bool,
    machine: &RefCell<HookMachine>,
    runtime: &CommandModeRuntime,
    tx: &Sender<HookSignal>,
) -> Option<Event> {
    let active = runtime.is_active();
    let outcome = machine.borrow_mut().handle(key, is_press, active);

    if outcome.enter {
        if let Some(expires_at_ms) = runtime.try_enter() {
            let _ = tx.send(HookSignal::Entered { expires_at_ms });
        }
    }
    if outcome.activity {
        if let Some(expires_at_ms) = runtime.extend_if_active() {
            let _ = tx.send(HookSignal::Activity { expires_at_ms });
        }
    }
    if let Some(reason) = outcome.exit {
        if runtime.deactivate() {
            let _ = tx.send(HookSignal::Exited { reason });
        }
    }
    if let Some(action) = outcome.action {
        let _ = tx.send(HookSignal::Action(action));
    }
    if outcome.toggle_hud {
        let _ = tx.send(HookSignal::ToggleHud);
    }

    if outcome.swallow {
        None
    } else {
        Some(event)
    }
}

pub fn spawn_hook(runtime: Arc<CommandModeRuntime>, tx: Sender<HookSignal>) -> HookHandle {
    let runtime_for_spawn_error = runtime.clone();
    let tx_for_spawn_error = tx.clone();

    let spawn_result = thread::Builder::new()
        .name("command-mode-hook".to_string())
        .spawn(move || {
            let machine = RefCell::new(HookMachine::new());
            let runtime_for_callback = runtime.clone();
            let tx_for_callback = tx.clone();

            let callback = move |event: Event| -> Option<Event> {
                let (key, is_press) = match event.event_type {
                    EventType::KeyPress(key) => (key, true),
                    EventType::KeyRelease(key) => (key, false),
                    // Never swallow mouse buttons, movement, or wheel events.
                    _ => return Some(event),
                };

                // Keep the original event to release the key if the handler
                // ever panics, so input cannot remain blocked.
                let fallback = event.clone();
                let processed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    process_key_event(
                        event,
                        key,
                        is_press,
                        &machine,
                        &runtime_for_callback,
                        &tx_for_callback,
                    )
                }));

                match processed {
                    Ok(result) => result,
                    Err(payload) => {
                        runtime_for_callback.deactivate();
                        let _ = tx_for_callback
                            .send(HookSignal::HookFailed(panic_message(payload)));
                        Some(fallback)
                    }
                }
            };

            let grab_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                rdev::grab(callback)
            }));

            match grab_result {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    runtime.deactivate();
                    let signal = if accessibility_status() == AccessibilityStatus::Denied {
                        HookSignal::PermissionDenied
                    } else {
                        HookSignal::HookFailed(format!("{error:?}"))
                    };
                    let _ = tx.send(signal);
                }
                Err(payload) => {
                    runtime.deactivate();
                    let _ = tx.send(HookSignal::HookFailed(panic_message(payload)));
                }
            }
        });

    if let Err(error) = spawn_result {
        runtime_for_spawn_error.deactivate();
        let _ = tx_for_spawn_error.send(HookSignal::HookFailed(format!(
            "failed to spawn command-mode hook thread: {error}"
        )));
    }

    HookHandle { _private: () }
}
