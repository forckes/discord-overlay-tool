use serde::Serialize;

pub const EVENT_COMMAND_MODE_CHANGED: &str = "command-mode-changed";
pub const EVENT_COMMAND_MODE_ACTIVITY: &str = "command-mode-activity";
pub const EVENT_COMMAND_ACTION: &str = "command-action";
pub const EVENT_OVERLAY_STATUS_CHANGED: &str = "overlay-status-changed";

pub const COMMAND_MODE_TIMEOUT_MS: u64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandModeExitReason {
    Escape,
    Toggle,
    Timeout,
    Shutdown,
    HookDisabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AccessibilityStatus {
    NotRequired,
    Granted,
    Denied,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum HookStatus {
    Starting,
    Running,
    PermissionDenied,
    Failed { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum CommandAction {
    Mute,
    Deafen,
    ToggleScreenShare,
    SelectChannel { index: u8 },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandModeState {
    pub active: bool,
    pub timeout_ms: u64,
    pub expires_at_ms: Option<u64>,
    pub last_exit_reason: Option<CommandModeExitReason>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlaySnapshot {
    pub revision: u64,
    pub command_mode: CommandModeState,
    pub hook_status: HookStatus,
    pub accessibility: AccessibilityStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandModeChanged {
    pub revision: u64,
    pub active: bool,
    pub reason: Option<CommandModeExitReason>,
    pub timeout_ms: u64,
    pub expires_at_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandModeActivity {
    pub revision: u64,
    pub expires_at_ms: u64,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandActionPayload {
    pub revision: u64,
    pub action: CommandAction,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayStatus {
    pub revision: u64,
    pub hook_status: HookStatus,
    pub accessibility: AccessibilityStatus,
}
