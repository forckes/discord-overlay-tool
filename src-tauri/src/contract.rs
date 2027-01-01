use serde::{Deserialize, Serialize};

pub const EVENT_COMMAND_MODE_CHANGED: &str = "command-mode-changed";
pub const EVENT_COMMAND_MODE_ACTIVITY: &str = "command-mode-activity";
pub const EVENT_COMMAND_ACTION: &str = "command-action";
pub const EVENT_COMMAND_SHEET_CHANGED: &str = "command-sheet-changed";
/// Deprecated alias event kept one release for the overlay bridge.
pub const EVENT_CHANNEL_SLOTS_CHANGED: &str = "channel-slots-changed";
pub const EVENT_GUILD_CHANNELS_CHANGED: &str = "guild-channels-changed";
pub const EVENT_SETTINGS_CHANGED: &str = "settings-changed";
pub const EVENT_SETTINGS_WINDOW_CHANGED: &str = "settings-window-changed";
pub const EVENT_OVERLAY_STATUS_CHANGED: &str = "overlay-status-changed";
pub const EVENT_DISCORD_VOICE_CHANGED: &str = "discord-voice-changed";
pub const EVENT_HUD_VISIBILITY_CHANGED: &str = "hud-visibility-changed";

pub const COMMAND_MODE_TIMEOUT_MS: u64 = 10_000;
pub const CONFIG_SCHEMA_VERSION: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandModeExitReason {
    Escape,
    Toggle,
    Timeout,
    Shutdown,
    HookDisabled,
    Hide,
    Join,
    Suspended,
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

/// Shared by contract payloads and `config.json` persistence ("auto" | "manual").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChannelOrderMode {
    #[default]
    Auto,
    Manual,
}

/// Operating mode for global hotkeys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyMode {
    CommandSheet,
    DirectOnly,
    Both,
}

impl Default for HotkeyMode {
    fn default() -> Self {
        Self::CommandSheet
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeybindModifier {
    Ctrl,
    Shift,
    Alt,
    Meta,
}

impl KeybindModifier {
    pub const ORDER: [KeybindModifier; 4] = [
        KeybindModifier::Meta,
        KeybindModifier::Ctrl,
        KeybindModifier::Alt,
        KeybindModifier::Shift,
    ];

    pub fn label(self) -> &'static str {
        match self {
            KeybindModifier::Ctrl => "Ctrl",
            KeybindModifier::Shift => "Shift",
            KeybindModifier::Alt => "Alt",
            KeybindModifier::Meta => "Meta",
        }
    }
}

/// A trigger key plus the exact modifier set required to fire it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyChord {
    #[serde(default)]
    pub modifiers: Vec<KeybindModifier>,
    pub key: String,
}

impl KeyChord {
    pub fn new(modifiers: &[KeybindModifier], key: &str) -> Self {
        Self {
            modifiers: modifiers.to_vec(),
            key: key.to_string(),
        }
    }

    /// Canonical modifier order (Meta, Ctrl, Alt, Shift) with duplicates removed.
    pub fn normalized(&self) -> Self {
        let mut modifiers = Vec::with_capacity(self.modifiers.len());
        for modifier in KeybindModifier::ORDER {
            if self.modifiers.contains(&modifier) {
                modifiers.push(modifier);
            }
        }
        Self {
            modifiers,
            key: self.key.clone(),
        }
    }

}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeybindAction {
    OpenCommandSheet,
    OpenChannelsSheet,
    ToggleHud,
    OpenSettings,
    DirectMute,
    DirectDeafen,
    DirectScreenShare,
    DirectLeave,
    DirectChannel1,
    DirectChannel2,
    DirectChannel3,
    DirectChannel4,
    DirectChannel5,
    DirectChannel6,
    DirectChannel7,
    DirectChannel8,
    DirectChannel9,
    DirectChannel0,
}

impl KeybindAction {
    pub const ALL: [KeybindAction; 18] = [
        KeybindAction::OpenCommandSheet,
        KeybindAction::OpenChannelsSheet,
        KeybindAction::ToggleHud,
        KeybindAction::OpenSettings,
        KeybindAction::DirectMute,
        KeybindAction::DirectDeafen,
        KeybindAction::DirectScreenShare,
        KeybindAction::DirectLeave,
        KeybindAction::DirectChannel1,
        KeybindAction::DirectChannel2,
        KeybindAction::DirectChannel3,
        KeybindAction::DirectChannel4,
        KeybindAction::DirectChannel5,
        KeybindAction::DirectChannel6,
        KeybindAction::DirectChannel7,
        KeybindAction::DirectChannel8,
        KeybindAction::DirectChannel9,
        KeybindAction::DirectChannel0,
    ];

    pub fn label(self) -> &'static str {
        match self {
            KeybindAction::OpenCommandSheet => "openCommandSheet",
            KeybindAction::OpenChannelsSheet => "openChannelsSheet",
            KeybindAction::ToggleHud => "toggleHud",
            KeybindAction::OpenSettings => "openSettings",
            KeybindAction::DirectMute => "directMute",
            KeybindAction::DirectDeafen => "directDeafen",
            KeybindAction::DirectScreenShare => "directScreenShare",
            KeybindAction::DirectLeave => "directLeave",
            KeybindAction::DirectChannel1 => "directChannel1",
            KeybindAction::DirectChannel2 => "directChannel2",
            KeybindAction::DirectChannel3 => "directChannel3",
            KeybindAction::DirectChannel4 => "directChannel4",
            KeybindAction::DirectChannel5 => "directChannel5",
            KeybindAction::DirectChannel6 => "directChannel6",
            KeybindAction::DirectChannel7 => "directChannel7",
            KeybindAction::DirectChannel8 => "directChannel8",
            KeybindAction::DirectChannel9 => "directChannel9",
            KeybindAction::DirectChannel0 => "directChannel0",
        }
    }

    /// Sheet/HUD chords that must carry at least one modifier.
    pub fn is_sheet_chord(self) -> bool {
        matches!(
            self,
            KeybindAction::OpenCommandSheet
                | KeybindAction::OpenChannelsSheet
                | KeybindAction::ToggleHud
        )
    }

    pub fn is_direct(self) -> bool {
        !matches!(
            self,
            KeybindAction::OpenCommandSheet
                | KeybindAction::OpenChannelsSheet
                | KeybindAction::ToggleHud
                | KeybindAction::OpenSettings
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeybindMap {
    pub open_command_sheet: Option<KeyChord>,
    pub open_channels_sheet: Option<KeyChord>,
    pub toggle_hud: Option<KeyChord>,
    pub open_settings: Option<KeyChord>,
    pub direct_mute: Option<KeyChord>,
    pub direct_deafen: Option<KeyChord>,
    pub direct_screen_share: Option<KeyChord>,
    pub direct_leave: Option<KeyChord>,
    pub direct_channel1: Option<KeyChord>,
    pub direct_channel2: Option<KeyChord>,
    pub direct_channel3: Option<KeyChord>,
    pub direct_channel4: Option<KeyChord>,
    pub direct_channel5: Option<KeyChord>,
    pub direct_channel6: Option<KeyChord>,
    pub direct_channel7: Option<KeyChord>,
    pub direct_channel8: Option<KeyChord>,
    pub direct_channel9: Option<KeyChord>,
    pub direct_channel0: Option<KeyChord>,
}

impl Default for KeybindMap {
    /// Missing `keybinds` object installs the default Phase 4 bindings.
    fn default() -> Self {
        Self {
            open_command_sheet: Some(KeyChord::new(
                &[KeybindModifier::Ctrl, KeybindModifier::Shift],
                "Space",
            )),
            open_channels_sheet: Some(KeyChord::new(
                &[KeybindModifier::Ctrl, KeybindModifier::Shift],
                "KeyC",
            )),
            toggle_hud: Some(KeyChord::new(
                &[KeybindModifier::Ctrl, KeybindModifier::Shift],
                "KeyH",
            )),
            open_settings: Some(KeyChord::new(
                &[KeybindModifier::Ctrl, KeybindModifier::Shift],
                "Comma",
            )),
            direct_mute: None,
            direct_deafen: None,
            direct_screen_share: None,
            direct_leave: None,
            direct_channel1: None,
            direct_channel2: None,
            direct_channel3: None,
            direct_channel4: None,
            direct_channel5: None,
            direct_channel6: None,
            direct_channel7: None,
            direct_channel8: None,
            direct_channel9: None,
            direct_channel0: None,
        }
    }
}

impl KeybindMap {
    pub fn get(&self, action: KeybindAction) -> Option<&KeyChord> {
        match action {
            KeybindAction::OpenCommandSheet => self.open_command_sheet.as_ref(),
            KeybindAction::OpenChannelsSheet => self.open_channels_sheet.as_ref(),
            KeybindAction::ToggleHud => self.toggle_hud.as_ref(),
            KeybindAction::OpenSettings => self.open_settings.as_ref(),
            KeybindAction::DirectMute => self.direct_mute.as_ref(),
            KeybindAction::DirectDeafen => self.direct_deafen.as_ref(),
            KeybindAction::DirectScreenShare => self.direct_screen_share.as_ref(),
            KeybindAction::DirectLeave => self.direct_leave.as_ref(),
            KeybindAction::DirectChannel1 => self.direct_channel1.as_ref(),
            KeybindAction::DirectChannel2 => self.direct_channel2.as_ref(),
            KeybindAction::DirectChannel3 => self.direct_channel3.as_ref(),
            KeybindAction::DirectChannel4 => self.direct_channel4.as_ref(),
            KeybindAction::DirectChannel5 => self.direct_channel5.as_ref(),
            KeybindAction::DirectChannel6 => self.direct_channel6.as_ref(),
            KeybindAction::DirectChannel7 => self.direct_channel7.as_ref(),
            KeybindAction::DirectChannel8 => self.direct_channel8.as_ref(),
            KeybindAction::DirectChannel9 => self.direct_channel9.as_ref(),
            KeybindAction::DirectChannel0 => self.direct_channel0.as_ref(),
        }
    }

    pub fn set(&mut self, action: KeybindAction, chord: Option<KeyChord>) {
        match action {
            KeybindAction::OpenCommandSheet => self.open_command_sheet = chord,
            KeybindAction::OpenChannelsSheet => self.open_channels_sheet = chord,
            KeybindAction::ToggleHud => self.toggle_hud = chord,
            KeybindAction::OpenSettings => self.open_settings = chord,
            KeybindAction::DirectMute => self.direct_mute = chord,
            KeybindAction::DirectDeafen => self.direct_deafen = chord,
            KeybindAction::DirectScreenShare => self.direct_screen_share = chord,
            KeybindAction::DirectLeave => self.direct_leave = chord,
            KeybindAction::DirectChannel1 => self.direct_channel1 = chord,
            KeybindAction::DirectChannel2 => self.direct_channel2 = chord,
            KeybindAction::DirectChannel3 => self.direct_channel3 = chord,
            KeybindAction::DirectChannel4 => self.direct_channel4 = chord,
            KeybindAction::DirectChannel5 => self.direct_channel5 = chord,
            KeybindAction::DirectChannel6 => self.direct_channel6 = chord,
            KeybindAction::DirectChannel7 => self.direct_channel7 = chord,
            KeybindAction::DirectChannel8 => self.direct_channel8 = chord,
            KeybindAction::DirectChannel9 => self.direct_channel9 = chord,
            KeybindAction::DirectChannel0 => self.direct_channel0 = chord,
        }
    }

}

/// One of the 10 most-recently-joined voice channels (slot 1..=10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelSlot {
    pub id: String,
    pub name: String,
    pub guild_id: Option<String>,
    pub guild_name: Option<String>,
    pub member_count: Option<u32>,
}

/// Legacy snapshot alias for the visible channel list.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelSlotsState {
    pub order_mode: ChannelOrderMode,
    pub selected_index: u8,
    pub slots: Vec<ChannelSlot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChannelListSource {
    Live,
    Cached,
    Recent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuildChannelsView {
    pub guild_id: Option<String>,
    pub guild_name: Option<String>,
    pub source: ChannelListSource,
    pub selected_index: u8,
    pub visible: Vec<ChannelSlot>,
    pub hidden: Vec<ChannelSlot>,
    pub hidden_view_open: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum CommandAction {
    Mute,
    Deafen,
    /// Synthesizes Ctrl+Shift+F10 at OS level with hook interception suppressed.
    ToggleScreenShare,
    /// SELECT_VOICE_CHANNEL with channel_id: null.
    LeaveChannel,
    /// Toggles channelsExpanded (window 248x196 <-> 248x420).
    ToggleChannelsExpanded,
    /// Zero-based slot index: keys 1..=9 -> 0..=8, key 0 -> 9.
    SelectChannel { index: u8 },
    /// Arrow Up/Down while expanded. delta: -1 up, +1 down.
    MoveChannelSelection { delta: i8 },
    /// Replaces CommitChannelSelection. Sentinel: Enter while expanded.
    SelectHighlightedChannel { channel_id: Option<String> },
    /// Shift+Up/Down while expanded.
    SwapChannelSlot { delta: i8 },
    /// Delete / Backspace / X while expanded.
    HideHighlightedChannel { channel_id: Option<String> },
    /// U while expanded: toggle the hidden-channels sub-view.
    ToggleHiddenChannelsView,
    /// Enter inside the hidden sub-view.
    RestoreHighlightedChannel { channel_id: Option<String> },
    /// R and Shift+U while expanded: restore every hidden channel of the guild.
    RestoreHiddenChannels { guild_id: Option<String> },
    /// `,` or `O` inside Command Mode.
    OpenSettings,
    /// Manual refresh chord.
    RefreshGuildChannels,
    MoveOverlay { dx: i32, dy: i32 },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandModeState {
    pub active: bool,
    pub channels_expanded: bool,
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
    pub discord: DiscordVoiceState,
    pub channels: GuildChannelsView,
    pub channel_slots: ChannelSlotsState,
    pub hud_visible: bool,
    pub hotkey_mode: HotkeyMode,
    pub settings_window_open: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandModeChanged {
    pub revision: u64,
    pub active: bool,
    pub channels_expanded: bool,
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
pub struct CommandSheetChanged {
    pub revision: u64,
    pub expanded: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelSlotsChanged {
    pub revision: u64,
    pub order_mode: ChannelOrderMode,
    pub selected_index: u8,
    pub slots: Vec<ChannelSlot>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuildChannelsChanged {
    pub revision: u64,
    pub guild_id: Option<String>,
    pub guild_name: Option<String>,
    pub source: ChannelListSource,
    pub selected_index: u8,
    pub visible: Vec<ChannelSlot>,
    pub hidden: Vec<ChannelSlot>,
    pub hidden_view_open: bool,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum DiscordConnectionState {
    Disconnected { message: String },
    Connecting { attempt: u32 },
    Authorizing,
    Connected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscordChannel {
    pub id: String,
    pub name: String,
    pub guild_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscordVoiceState {
    pub revision: u64,
    pub connection: DiscordConnectionState,
    pub muted: bool,
    pub deafened: bool,
    pub channel: Option<DiscordChannel>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudVisibilityChanged {
    pub revision: u64,
    pub visible: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuildSettingsSummary {
    pub guild_id: String,
    pub guild_name: Option<String>,
    pub channel_count: u32,
    pub hidden_count: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsState {
    pub revision: u64,
    pub hotkey_mode: HotkeyMode,
    pub keybinds: KeybindMap,
    pub accessibility: AccessibilityStatus,
    pub hook_status: HookStatus,
    pub discord_connected: bool,
    pub last_active_guild_id: Option<String>,
    pub guilds: Vec<GuildSettingsSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsChanged {
    pub revision: u64,
    pub state: SettingsState,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsWindowChanged {
    pub revision: u64,
    pub open: bool,
    pub focused: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsPatch {
    pub hotkey_mode: Option<HotkeyMode>,
    pub keybinds: Option<KeybindMap>,
}
