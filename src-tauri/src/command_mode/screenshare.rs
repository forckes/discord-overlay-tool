use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::contract::AccessibilityStatus;

use super::accessibility::accessibility_status;
use super::hook::HookShared;

/// The user must bind Discord's "Toggle Screen Share" keybind to this chord.
pub const SCREENSHARE_CHORD_LABEL: &str = "Ctrl+Shift+F10";

const SUPPRESS_TAIL_MS: u64 = 60;
const SUPPRESS_WATCHDOG_MS: u64 = 1_000;

#[cfg(target_os = "windows")]
mod platform {
    use std::time::Duration;

    use super::SCREENSHARE_CHORD_LABEL;

    const INPUT_KEYBOARD: u32 = 1;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const MAPVK_VK_TO_VSC: u32 = 0;
    const VK_CONTROL: u16 = 0x11;
    const VK_SHIFT: u16 = 0x10;
    const VK_F10: u16 = 0x79;
    const MODIFIER_HOLD_MS: u64 = 35;

    #[repr(C)]
    #[derive(Clone, Copy)]
    #[allow(dead_code)]
    struct MouseInput {
        dx: i32,
        dy: i32,
        mouse_data: u32,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    #[allow(dead_code)]
    struct KeybdInput {
        w_vk: u16,
        w_scan: u16,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    #[allow(dead_code)]
    struct HardwareInput {
        u_msg: u32,
        w_param_l: u16,
        w_param_h: u16,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    #[allow(dead_code)]
    union InputUnion {
        mi: MouseInput,
        ki: KeybdInput,
        hi: HardwareInput,
    }

    #[repr(C)]
    struct Input {
        r#type: u32,
        u: InputUnion,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SendInput(c_inputs: u32, p_inputs: *const Input, cb_size: i32) -> u32;
        fn MapVirtualKeyW(u_code: u32, u_map_type: u32) -> u32;
    }

    fn key_event(vk: u16, flags: u32) -> Input {
        // Chromium/Electron ignores synthetic keystrokes without a valid
        // hardware scan code, so resolve it for every event.
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
        Input {
            r#type: INPUT_KEYBOARD,
            u: InputUnion {
                ki: KeybdInput {
                    w_vk: vk,
                    w_scan: scan,
                    dw_flags: flags,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        }
    }

    fn send_events(events: &[Input], phase: &str) -> Result<(), String> {
        // SAFETY: `events` is a correctly laid-out INPUT array for the
        // duration of the call and the size matches Win32's INPUT.
        let sent = unsafe {
            SendInput(
                events.len() as u32,
                events.as_ptr(),
                std::mem::size_of::<Input>() as i32,
            )
        };
        if sent != events.len() as u32 {
            return Err(format!(
                "SendInput ({phase}) injected {sent}/{} events: {}",
                events.len(),
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    pub fn synthesize() -> Result<(), String> {
        let key_down = [
            key_event(VK_CONTROL, 0),
            key_event(VK_SHIFT, 0),
            key_event(VK_F10, 0),
        ];
        send_events(&key_down, "key-down")?;

        // Give Electron's global shortcut listener time to register the held
        // Ctrl+Shift modifiers before F10 arrives.
        std::thread::sleep(Duration::from_millis(MODIFIER_HOLD_MS));

        let key_up = [
            key_event(VK_F10, KEYEVENTF_KEYUP),
            key_event(VK_SHIFT, KEYEVENTF_KEYUP),
            key_event(VK_CONTROL, KEYEVENTF_KEYUP),
        ];
        send_events(&key_up, "key-up")?;

        // Known limitation: Windows UIPI blocks synthetic input into an
        // elevated Discord client unless this overlay is elevated too.
        eprintln!(
            "[screenshare] synthesized {SCREENSHARE_CHORD_LABEL} with scan codes (Windows UIPI: an elevated Discord client rejects input from a non-elevated sender)"
        );
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::c_void;

    type CGEventSourceRef = *mut c_void;
    type CGEventRef = *mut c_void;

    const KVK_F10: u16 = 0x6D;
    const FLAGS_CONTROL: u64 = 0x0004_0000;
    const FLAGS_SHIFT: u64 = 0x0002_0000;
    const CG_HID_EVENT_TAP: u32 = 0;
    const HID_SYSTEM_STATE: i32 = 1;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceCreate(state_id: i32) -> CGEventSourceRef;
        fn CGEventCreateKeyboardEvent(
            source: CGEventSourceRef,
            virtual_key: u16,
            key_down: bool,
        ) -> CGEventRef;
        fn CGEventSetFlags(event: CGEventRef, flags: u64);
        fn CGEventPost(tap: u32, event: CGEventRef);
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    pub fn synthesize() -> Result<(), String> {
        // SAFETY: CoreGraphics/CoreFoundation calls use valid FFI types and
        // every returned object is released before returning.
        unsafe {
            let source = CGEventSourceCreate(HID_SYSTEM_STATE);
            if source.is_null() {
                return Err("CGEventSourceCreate returned null".to_string());
            }

            for key_down in [true, false] {
                let event = CGEventCreateKeyboardEvent(source, KVK_F10, key_down);
                if event.is_null() {
                    CFRelease(source as *const c_void);
                    return Err("CGEventCreateKeyboardEvent returned null".to_string());
                }
                CGEventSetFlags(event, FLAGS_CONTROL | FLAGS_SHIFT);
                CGEventPost(CG_HID_EVENT_TAP, event);
                CFRelease(event as *const c_void);
            }

            CFRelease(source as *const c_void);
        }
        Ok(())
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod platform {
    pub fn synthesize() -> Result<(), String> {
        Err("screen share key synthesis is not implemented on this platform".to_string())
    }
}

struct SuppressGuard<'a> {
    flag: &'a AtomicBool,
}

impl Drop for SuppressGuard<'_> {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

/// Synthesizes the screen-share chord on a dedicated thread while the hook
/// ignores its own synthetic events. Failures are logged and never panic the
/// command-mode controller.
pub fn trigger_screen_share(shared: Arc<HookShared>) {
    if accessibility_status() == AccessibilityStatus::Denied {
        eprintln!(
            "[screenshare] accessibility permission is required to synthesize {SCREENSHARE_CHORD_LABEL}"
        );
        return;
    }

    let spawn_result = thread::Builder::new()
        .name("screenshare".to_string())
        .spawn(move || {
            let watchdog_shared = shared.clone();
            if let Err(error) = thread::Builder::new()
                .name("screenshare-watchdog".to_string())
                .spawn(move || {
                    thread::sleep(Duration::from_millis(SUPPRESS_WATCHDOG_MS));
                    watchdog_shared.suppress_input.store(false, Ordering::SeqCst);
                })
            {
                eprintln!("[screenshare] failed to spawn watchdog thread: {error}");
            }

            shared.suppress_input.store(true, Ordering::SeqCst);
            let _guard = SuppressGuard {
                flag: &shared.suppress_input,
            };

            if let Err(error) = platform::synthesize() {
                eprintln!("[screenshare] failed to synthesize {SCREENSHARE_CHORD_LABEL}: {error}");
            }

            thread::sleep(Duration::from_millis(SUPPRESS_TAIL_MS));
        });

    if let Err(error) = spawn_result {
        eprintln!("[screenshare] failed to spawn synthesis thread: {error}");
    }
}
