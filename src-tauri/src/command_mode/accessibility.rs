use crate::contract::AccessibilityStatus;

#[cfg(target_os = "macos")]
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

pub fn accessibility_status() -> AccessibilityStatus {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: AXIsProcessTrusted is a side-effect-free process query.
        if unsafe { AXIsProcessTrusted() } {
            AccessibilityStatus::Granted
        } else {
            AccessibilityStatus::Denied
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        AccessibilityStatus::NotRequired
    }
}
