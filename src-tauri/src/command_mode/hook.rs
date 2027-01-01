use std::any::Any;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, PoisonError, RwLock};
use std::thread;

#[cfg(not(target_os = "windows"))]
use rdev::EventType;

use crate::contract::{AccessibilityStatus, CommandAction, CommandModeExitReason, HookStatus};

use super::accessibility::accessibility_status;
use super::keymap::{KeyId, Keymap};
use super::machine::{HookContext, HookMachine};
use super::runtime::CommandModeRuntime;

const GATE_ACTIVE: u32 = 0b01;
const GATE_EXPANDED: u32 = 0b10;

/// Bit 0 = command mode active, bit 1 = command sheet (channels) expanded.
///
/// Written only from `AppState` publish paths under the publisher mutex; read
/// once per key event so the hook can never observe a stale `expanded` or an
/// `expanded` without `active`.
#[derive(Debug, Default)]
pub struct SheetGate(AtomicU32);

impl SheetGate {
    pub fn new() -> Self {
        Self(AtomicU32::new(0))
    }

    pub fn set(&self, active: bool, expanded: bool) {
        let value = (active as u32) | ((expanded as u32) << 1);
        self.0.store(value, Ordering::SeqCst);
    }

    pub fn load(&self) -> (bool, bool) {
        let value = self.0.load(Ordering::SeqCst);
        (value & GATE_ACTIVE != 0, value & GATE_EXPANDED != 0)
    }
}

const CTX_HIDDEN_VIEW_OPEN: u32 = 0b00001;
const CTX_TOAST_VISIBLE: u32 = 0b00010;
const CTX_TOAST_EXPANDED: u32 = 0b00100;
const CTX_MINI_CHAT_PINNED: u32 = 0b01000;
const CTX_TEXT_INPUT_ACTIVE: u32 = 0b10000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HookContextFlags {
    pub hidden_view_open: bool,
    pub toast_visible: bool,
    pub toast_expanded: bool,
    pub mini_chat_pinned: bool,
    pub text_input_active: bool,
}

/// Shared state read by the low-level hook callback and the screen-share
/// synthesizer.
pub struct HookShared {
    pub gate: SheetGate,
    /// While true the hook callback passes events through untouched so its own
    /// synthesized keys are never swallowed.
    pub suppress_input: AtomicBool,
    /// While true (settings window focused) every key passes through so
    /// keybind recording captures clean keys.
    pub suspended: AtomicBool,
    context_flags: AtomicU32,
    keymap: RwLock<Arc<Keymap>>,
}

impl HookShared {
    pub fn new(keymap: Keymap) -> Self {
        Self {
            gate: SheetGate::new(),
            suppress_input: AtomicBool::new(false),
            suspended: AtomicBool::new(false),
            context_flags: AtomicU32::new(0),
            keymap: RwLock::new(Arc::new(keymap)),
        }
    }

    pub fn set_context_flags(&self, flags: HookContextFlags) {
        let mut value = 0u32;
        if flags.hidden_view_open {
            value |= CTX_HIDDEN_VIEW_OPEN;
        }
        if flags.toast_visible {
            value |= CTX_TOAST_VISIBLE;
        }
        if flags.toast_expanded {
            value |= CTX_TOAST_EXPANDED;
        }
        if flags.mini_chat_pinned {
            value |= CTX_MINI_CHAT_PINNED;
        }
        if flags.text_input_active {
            value |= CTX_TEXT_INPUT_ACTIVE;
        }
        self.context_flags.store(value, Ordering::SeqCst);
    }

    pub fn context_flags(&self) -> HookContextFlags {
        let value = self.context_flags.load(Ordering::SeqCst);
        HookContextFlags {
            hidden_view_open: value & CTX_HIDDEN_VIEW_OPEN != 0,
            toast_visible: value & CTX_TOAST_VISIBLE != 0,
            toast_expanded: value & CTX_TOAST_EXPANDED != 0,
            mini_chat_pinned: value & CTX_MINI_CHAT_PINNED != 0,
            text_input_active: value & CTX_TEXT_INPUT_ACTIVE != 0,
        }
    }

    pub fn keymap(&self) -> Arc<Keymap> {
        self.keymap
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Hot-swaps the compiled keymap without restarting the hook thread.
    pub fn set_keymap(&self, keymap: Keymap) {
        *self
            .keymap
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Arc::new(keymap);
    }

    pub fn set_suspended(&self, suspended: bool) {
        self.suspended.store(suspended, Ordering::SeqCst);
    }
}

pub enum HookSignal {
    Entered {
        expires_at_ms: u64,
        expanded: bool,
    },
    Activity {
        expires_at_ms: u64,
    },
    Exited {
        reason: CommandModeExitReason,
    },
    Action(CommandAction),
    DirectAction(CommandAction),
    ToggleHud,
    OpenSettings,
    HookFailed(String),
    PermissionDenied,
}

/// Detached marker returned by `spawn_hook`; the grab loop blocks on its own thread.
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

struct KeyProcessor {
    machine: RefCell<HookMachine>,
    runtime: Arc<CommandModeRuntime>,
    shared: Arc<HookShared>,
    tx: Sender<HookSignal>,
}

impl KeyProcessor {
    fn new(
        runtime: Arc<CommandModeRuntime>,
        tx: Sender<HookSignal>,
        shared: Arc<HookShared>,
    ) -> Self {
        Self {
            machine: RefCell::new(HookMachine::new()),
            runtime,
            shared,
            tx,
        }
    }

    fn report_panic(&self, payload: Box<dyn Any + Send>) {
        self.runtime.deactivate();
        let _ = self
            .tx
            .send(HookSignal::HookFailed(panic_message(payload)));
    }

    /// Handles a single key event. Returns `true` when the hook must swallow
    /// the event and `false` when it must pass through untouched.
    fn process(&self, key: KeyId, is_press: bool) -> bool {
        // While synthesizing our own keys, or while suspended for keybind
        // recording, let every event pass through untouched.
        if self.shared.suppress_input.load(Ordering::SeqCst)
            || self.shared.suspended.load(Ordering::SeqCst)
        {
            return false;
        }

        let processed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.process_inner(key, is_press)
        }));

        match processed {
            Ok(swallow) => swallow,
            Err(payload) => {
                // A panic must never leave input blocked; pass the event
                // through and report the failure so the controller can
                // deactivate command mode.
                self.report_panic(payload);
                false
            }
        }
    }

    fn process_inner(&self, key: KeyId, is_press: bool) -> bool {
        let (active, expanded) = self.shared.gate.load();
        let flags = self.shared.context_flags();
        let keymap = self.shared.keymap();
        let outcome = self.machine.borrow_mut().handle(
            key,
            is_press,
            HookContext {
                active,
                expanded,
                hidden_view_open: flags.hidden_view_open,
                toast_visible: flags.toast_visible,
                toast_expanded: flags.toast_expanded,
                mini_chat_pinned: flags.mini_chat_pinned,
                text_input_active: flags.text_input_active,
            },
            &keymap,
        );

        if outcome.enter {
            if let Some(expires_at_ms) = self.runtime.try_enter() {
                let _ = self.tx.send(HookSignal::Entered {
                    expires_at_ms,
                    expanded: outcome.expanded_on_enter,
                });
            }
        }
        if outcome.activity {
            if let Some(expires_at_ms) = self.runtime.extend_if_active() {
                let _ = self.tx.send(HookSignal::Activity { expires_at_ms });
            }
        }
        if let Some(reason) = outcome.exit {
            if self.runtime.deactivate() {
                let _ = self.tx.send(HookSignal::Exited { reason });
            }
        }
        if let Some(action) = outcome.action {
            let _ = self.tx.send(HookSignal::Action(action));
        } else if outcome.open_settings {
            let _ = self.tx.send(HookSignal::OpenSettings);
        }
        if let Some(action) = outcome.direct_action {
            let _ = self.tx.send(HookSignal::DirectAction(action));
        }
        if outcome.toggle_hud {
            let _ = self.tx.send(HookSignal::ToggleHud);
        }

        outcome.swallow
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::panic::{self, AssertUnwindSafe};
    use std::ptr;

    use super::{KeyId, KeyProcessor};

    // Low-level keyboard hook and the messages it receives.
    const WH_KEYBOARD_LL: i32 = 13;
    const HC_ACTION: i32 = 0;
    const WM_KEYDOWN: usize = 0x0100;
    const WM_KEYUP: usize = 0x0101;
    const WM_SYSKEYDOWN: usize = 0x0104;
    const WM_SYSKEYUP: usize = 0x0105;

    // KBDLLHOOKSTRUCT.flags: the event was injected by SendInput, keybd_event,
    // etc. Synthetic events from our screen-share synthesizer carry this flag.
    const LLKHF_INJECTED: u32 = 0x10;
    // Extended key (numpad Enter, arrows, right-side modifiers).
    const LLKHF_EXTENDED: u32 = 0x01;

    #[repr(C)]
    struct KbdLlHookStruct {
        vk_code: u32,
        scan_code: u32,
        flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: *mut c_void,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SetWindowsHookExW(
            id_hook: i32,
            lpfn: Option<unsafe extern "system" fn(i32, usize, isize) -> isize>,
            hmod: *mut c_void,
            thread_id: u32,
        ) -> *mut c_void;
        fn CallNextHookEx(
            hhk: *mut c_void,
            n_code: i32,
            w_param: usize,
            l_param: isize,
        ) -> isize;
        fn UnhookWindowsHookEx(hhk: *mut c_void) -> i32;
        fn GetMessageW(
            lp_msg: *mut Msg,
            hwnd: *mut c_void,
            msg_filter_min: u32,
            msg_filter_max: u32,
        ) -> i32;
        fn TranslateMessage(lp_msg: *const Msg) -> i32;
        fn DispatchMessageW(lp_msg: *const Msg) -> isize;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> *mut c_void;
    }

    thread_local! {
        static PROCESSOR: RefCell<Option<KeyProcessor>> = RefCell::new(None);
    }

    unsafe extern "system" fn keyboard_proc(code: i32, wparam: usize, lparam: isize) -> isize {
        if code == HC_ACTION && lparam != 0 {
            // SAFETY: For HC_ACTION the OS passes a valid KBDLLHOOKSTRUCT
            // pointer in lparam for the duration of this callback.
            let info = unsafe { &*(lparam as *const KbdLlHookStruct) };

            // Ignore events injected by our own SendInput synthesis (and any
            // other injected input). Returning CallNextHookEx lets them pass
            // through untouched instead of being swallowed or rewritten.
            if (info.flags & LLKHF_INJECTED) != 0 {
                return unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) };
            }

            let is_press = match wparam {
                WM_KEYDOWN | WM_SYSKEYDOWN => Some(true),
                WM_KEYUP | WM_SYSKEYUP => Some(false),
                _ => None,
            };

            if let Some(is_press) = is_press {
                let extended = (info.flags & LLKHF_EXTENDED) != 0;
                let key = KeyId::from_vk(info.vk_code, extended);
                let result = panic::catch_unwind(AssertUnwindSafe(|| {
                    PROCESSOR.with(|cell| {
                        cell.borrow()
                            .as_ref()
                            .map(|processor| processor.process(key, is_press))
                            .unwrap_or(false)
                    })
                }));

                match result {
                    Ok(true) => return 1,
                    Ok(false) => {}
                    Err(payload) => {
                        // Never let a panic unwind through the FFI callback:
                        // pass the event through and report the failure.
                        PROCESSOR.with(|cell| {
                            if let Ok(borrow) = cell.try_borrow() {
                                if let Some(processor) = borrow.as_ref() {
                                    processor.report_panic(payload);
                                }
                            }
                        });
                    }
                }
            }
        }

        unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) }
    }

    pub fn run_grab(processor: KeyProcessor) -> Result<(), String> {
        PROCESSOR.with(|cell| {
            *cell.borrow_mut() = Some(processor);
        });

        // SAFETY: null requests the module handle for the current executable,
        // which is valid for a thread-level WH_KEYBOARD_LL hook.
        let module = unsafe { GetModuleHandleW(ptr::null()) };
        let hook =
            unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0) };
        if hook.is_null() {
            let error = std::io::Error::last_os_error();
            PROCESSOR.with(|cell| {
                cell.borrow_mut().take();
            });
            return Err(format!("SetWindowsHookExW failed: {error}"));
        }

        // SAFETY: MSG is a plain C struct for which all-zero is valid.
        let mut msg: Msg = unsafe { std::mem::zeroed() };
        let result = loop {
            // SAFETY: msg is a valid out-pointer and the other parameters ask
            // for all messages on this thread, which pumps the hook callback.
            let ret = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
            if ret == -1 {
                let error = std::io::Error::last_os_error();
                break Err(format!("GetMessageW failed: {error}"));
            }
            if ret == 0 {
                break Ok(());
            }
            // SAFETY: GetMessageW returned a valid message in msg.
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        };

        // SAFETY: hook is the HHOOK returned by a successful SetWindowsHookExW.
        unsafe {
            UnhookWindowsHookEx(hook);
        }
        PROCESSOR.with(|cell| {
            cell.borrow_mut().take();
        });
        result
    }
}

#[cfg(target_os = "windows")]
fn run_grab(processor: KeyProcessor) -> Result<(), String> {
    windows::run_grab(processor)
}

#[cfg(not(target_os = "windows"))]
fn run_grab(processor: KeyProcessor) -> Result<(), String> {
    rdev::grab(move |event| match event.event_type {
        EventType::KeyPress(key) => {
            if processor.process(KeyId::from_rdev(key), true) {
                None
            } else {
                Some(event)
            }
        }
        EventType::KeyRelease(key) => {
            if processor.process(KeyId::from_rdev(key), false) {
                None
            } else {
                Some(event)
            }
        }
        // Never swallow mouse buttons, movement, or wheel events.
        _ => Some(event),
    })
    .map_err(|error| format!("{error:?}"))
}

pub fn spawn_hook(
    runtime: Arc<CommandModeRuntime>,
    tx: Sender<HookSignal>,
    shared: Arc<HookShared>,
) -> HookHandle {
    let runtime_for_spawn_error = runtime.clone();
    let tx_for_spawn_error = tx.clone();

    let spawn_result = thread::Builder::new()
        .name("command-mode-hook".to_string())
        .spawn(move || {
            let processor = KeyProcessor::new(runtime.clone(), tx.clone(), shared);

            let grab_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                run_grab(processor)
            }));

            match grab_result {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    runtime.deactivate();
                    let signal = if accessibility_status() == AccessibilityStatus::Denied {
                        HookSignal::PermissionDenied
                    } else {
                        HookSignal::HookFailed(error)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_gate_packs_active_and_expanded_atomically() {
        let gate = SheetGate::new();
        assert_eq!(gate.load(), (false, false));
        gate.set(true, false);
        assert_eq!(gate.load(), (true, false));
        gate.set(true, true);
        assert_eq!(gate.load(), (true, true));
        gate.set(false, false);
        assert_eq!(gate.load(), (false, false));
    }

    #[test]
    fn suspended_hook_passes_every_key_through() {
        let keymap = Keymap::compile(
            crate::contract::HotkeyMode::CommandSheet,
            &crate::contract::KeybindMap::default(),
        )
        .unwrap();
        let shared = Arc::new(HookShared::new(keymap));
        shared.set_suspended(true);
        let (tx, _rx) = std::sync::mpsc::channel();
        let runtime = Arc::new(CommandModeRuntime::new(10_000));
        let processor = KeyProcessor::new(runtime, tx, shared.clone());

        // Even the default openCommandSheet chord passes through while suspended.
        assert!(!processor.process(KeyId::CtrlL, true));
        assert!(!processor.process(KeyId::ShiftL, true));
        assert!(!processor.process(KeyId::Space, true));
        assert!(!processor.process(KeyId::Space, false));

        shared.set_suspended(false);
        assert!(!processor.process(KeyId::CtrlL, true));
        assert!(!processor.process(KeyId::ShiftL, true));
        assert!(processor.process(KeyId::Space, true));
    }
}
