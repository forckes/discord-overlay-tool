use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::channels::{self, DiscordChannelInfo};
use crate::contract::{
    ChannelOrderMode, HotkeyMode, KeybindAction, KeybindMap, PinnedChatDisplayMode,
    PinnedChatHeightPreset, PresenceOverride, CONFIG_SCHEMA_VERSION, TOAST_TIMEOUT_DEFAULT_MS,
    TOAST_TIMEOUT_MAX_MS, TOAST_TIMEOUT_MIN_MS,
};

pub const MAX_SAVED_CHANNELS: usize = 10;
pub const MAX_GUILD_ORDERED_CHANNELS: usize = 64;
pub const MAX_HIDDEN_CHANNELS: usize = 64;
pub const MAX_GUILDS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayPosition {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedVoiceChannel {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub guild_id: Option<String>,
    #[serde(default)]
    pub guild_name: Option<String>,
}

/// Per-guild persisted voice-channel profile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GuildChannelConfig {
    pub guild_name: Option<String>,
    pub ordered_channel_ids: Vec<String>,
    pub hidden_channel_ids: Vec<String>,
    pub channel_names: BTreeMap<String, String>,
    pub updated_at_ms: u64,
}

impl GuildChannelConfig {
    /// Hides a channel; it must already exist in the persisted order.
    pub fn hide_channel(&mut self, channel_id: &str) -> Result<bool, String> {
        if !self.ordered_channel_ids.iter().any(|id| id == channel_id) {
            return Err("channel not in guild order".to_string());
        }
        if self.hidden_channel_ids.iter().any(|id| id == channel_id) {
            return Ok(false);
        }
        self.hidden_channel_ids.push(channel_id.to_string());
        Ok(true)
    }

    /// `Some(id)` removes one id from the hidden set; `None` clears it.
    pub fn restore_channel(&mut self, channel_id: Option<&str>) -> Result<bool, String> {
        match channel_id {
            Some(id) => {
                if !self.ordered_channel_ids.iter().any(|cid| cid == id) {
                    return Err("channel not in guild order".to_string());
                }
                let before = self.hidden_channel_ids.len();
                self.hidden_channel_ids.retain(|cid| cid != id);
                Ok(self.hidden_channel_ids.len() != before)
            }
            None => {
                let changed = !self.hidden_channel_ids.is_empty();
                self.hidden_channel_ids.clear();
                Ok(changed)
            }
        }
    }

    /// Moves a visible channel to absolute visible index `to_index`; hidden ids
    /// are kept after the visible ones in the rewritten order.
    pub fn reorder_channel(&mut self, channel_id: &str, to_index: usize) -> Result<bool, String> {
        let hidden: HashSet<String> = self.hidden_channel_ids.iter().cloned().collect();
        let mut visible: Vec<String> = self
            .ordered_channel_ids
            .iter()
            .filter(|id| !hidden.contains(*id))
            .cloned()
            .collect();
        let from = visible
            .iter()
            .position(|id| id == channel_id)
            .ok_or_else(|| "channel not in guild order".to_string())?;
        if visible.is_empty() {
            return Ok(false);
        }
        let to = to_index.min(visible.len() - 1);
        if from == to {
            return Ok(false);
        }
        channels::move_item(&mut visible, from, to);
        visible.extend(
            self.ordered_channel_ids
                .iter()
                .filter(|id| hidden.contains(*id))
                .cloned(),
        );
        if visible == self.ordered_channel_ids {
            return Ok(false);
        }
        self.ordered_channel_ids = visible;
        Ok(true)
    }

    pub fn normalize(&mut self) {
        let mut seen = HashSet::new();
        let mut ordered = Vec::with_capacity(self.ordered_channel_ids.len());
        for id in std::mem::take(&mut self.ordered_channel_ids) {
            if id.is_empty() || !seen.insert(id.clone()) {
                continue;
            }
            ordered.push(id);
            if ordered.len() >= MAX_GUILD_ORDERED_CHANNELS {
                break;
            }
        }
        self.ordered_channel_ids = ordered;

        let mut seen_hidden = HashSet::new();
        let mut hidden = Vec::with_capacity(self.hidden_channel_ids.len());
        for id in std::mem::take(&mut self.hidden_channel_ids) {
            if id.is_empty() || !seen_hidden.insert(id.clone()) {
                continue;
            }
            hidden.push(id);
            if hidden.len() >= MAX_HIDDEN_CHANNELS {
                break;
            }
        }
        self.hidden_channel_ids = hidden;

        let order_set: HashSet<&str> = self.ordered_channel_ids.iter().map(String::as_str).collect();
        self.channel_names
            .retain(|id, _| order_set.contains(id.as_str()));
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub schema_version: u32,
    pub overlay_position: Option<OverlayPosition>,
    pub hotkey_mode: HotkeyMode,
    pub keybinds: KeybindMap,
    pub last_active_guild_id: Option<String>,
    pub guilds: BTreeMap<String, GuildChannelConfig>,
    /// Legacy cross-guild fallback (newest-joined first, cap 10).
    pub voice_channels: Vec<SavedVoiceChannel>,
    /// Legacy, read-only after migration.
    pub channel_order_mode: ChannelOrderMode,
    pub close_sheet_on_action: bool,
    pub notifications_enabled: bool,
    pub notify_dms: bool,
    pub toast_timeout_ms: u64,
    pub presence_override: PresenceOverride,
    pub pinned_chat_channel_id: Option<String>,
    pub pinned_chat_webhook_url: Option<String>,
    pub pinned_chat_display_mode: PinnedChatDisplayMode,
    pub pinned_chat_auto_hide_sec: u32,
    /// Three-tier pinned mini-chat height budget: compact / standard / tall.
    pub pinned_chat_height_preset: PinnedChatHeightPreset,
    /// Discord bot token for REST message sending (`Authorization: Bot …`).
    pub bot_token: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            overlay_position: None,
            hotkey_mode: HotkeyMode::default(),
            keybinds: KeybindMap::default(),
            last_active_guild_id: None,
            guilds: BTreeMap::new(),
            voice_channels: Vec::new(),
            channel_order_mode: ChannelOrderMode::default(),
            close_sheet_on_action: true,
            notifications_enabled: true,
            notify_dms: true,
            toast_timeout_ms: TOAST_TIMEOUT_DEFAULT_MS,
            presence_override: PresenceOverride::Auto,
            pinned_chat_channel_id: None,
            pinned_chat_webhook_url: None,
            pinned_chat_display_mode: PinnedChatDisplayMode::Always,
            pinned_chat_auto_hide_sec: 8,
            pinned_chat_height_preset: PinnedChatHeightPreset::Standard,
            bot_token: None,
        }
    }
}

/// Trims, strips a leading `Bot ` prefix, maps blank values to `None`, and
/// rejects values that still contain whitespace.
fn normalize_bot_token(token: Option<String>) -> Option<String> {
    let trimmed = token?.trim().to_string();
    let stripped = trimmed.strip_prefix("Bot ").unwrap_or(&trimmed).trim();
    if stripped.is_empty() || stripped.chars().any(char::is_whitespace) {
        return None;
    }
    Some(stripped.to_string())
}

pub fn valid_webhook_url(url: &str) -> bool {
    url.starts_with("https://discord.com/api/webhooks/")
        || url.starts_with("https://discordapp.com/api/webhooks/")
}

impl AppConfig {
    /// Upgrades a loaded config to schema v4 in place.
    ///
    /// `source_schema_version` is the raw `schemaVersion` from the file (0 when
    /// absent, i.e. a Phase 2/3 config). Missing `keybinds` already received
    /// defaults during deserialization via `AppConfig::default()`; a present
    /// `keybinds` object is never overwritten.
    pub fn migrate(&mut self, source_schema_version: u32) -> bool {
        if source_schema_version > CONFIG_SCHEMA_VERSION {
            eprintln!(
                "[config] config schemaVersion {source_schema_version} is newer than supported {CONFIG_SCHEMA_VERSION}; keeping values without downgrading"
            );
            self.schema_version = source_schema_version;
            return false;
        }

        let mut migrated = false;
        if source_schema_version < CONFIG_SCHEMA_VERSION {
            if self.guilds.is_empty()
                && self
                    .voice_channels
                    .iter()
                    .any(|channel| channel.guild_id.as_deref().is_some_and(|id| !id.is_empty()))
            {
                self.seed_guilds_from_voice_channels();
            }
            self.schema_version = CONFIG_SCHEMA_VERSION;
            migrated = true;
        } else if self.guilds.is_empty()
            && self
                .voice_channels
                .iter()
                .any(|channel| channel.guild_id.as_deref().is_some_and(|id| !id.is_empty()))
        {
            self.seed_guilds_from_voice_channels();
        }

        migrated
    }

    fn seed_guilds_from_voice_channels(&mut self) {
        for channel in &self.voice_channels {
            let Some(guild_id) = channel.guild_id.clone().filter(|id| !id.is_empty()) else {
                continue;
            };
            let profile = self.guilds.entry(guild_id.clone()).or_insert_with(|| {
                GuildChannelConfig {
                    guild_name: channel.guild_name.clone(),
                    ..GuildChannelConfig::default()
                }
            });
            if profile.guild_name.is_none() {
                profile.guild_name = channel.guild_name.clone();
            }
            if channel.id.is_empty() {
                continue;
            }
            if !profile.ordered_channel_ids.contains(&channel.id) {
                profile.ordered_channel_ids.push(channel.id.clone());
            }
            if !channel.name.is_empty() {
                profile
                    .channel_names
                    .insert(channel.id.clone(), channel.name.clone());
            }
            if self.last_active_guild_id.is_none() {
                self.last_active_guild_id = Some(guild_id);
            }
        }
    }

    /// Drops empty/duplicate ids, clamps caps, and prunes empty guild entries.
    pub fn normalize(&mut self) {
        self.voice_channels =
            channels::normalize_channels(std::mem::take(&mut self.voice_channels));

        for action in KeybindAction::ALL {
            if let Some(chord) = self.keybinds.get(action).cloned() {
                let normalized = chord.normalized();
                if normalized.key.is_empty() {
                    self.keybinds.set(action, None);
                } else if normalized != chord {
                    self.keybinds.set(action, Some(normalized));
                }
            }
        }

        let mut profiles = std::mem::take(&mut self.guilds);
        profiles.retain(|guild_id, profile| {
            if guild_id.is_empty() {
                return false;
            }
            profile.normalize();
            !profile.ordered_channel_ids.is_empty() || !profile.hidden_channel_ids.is_empty()
        });
        if profiles.len() > MAX_GUILDS {
            let mut ids: Vec<(String, u64)> = profiles
                .iter()
                .map(|(id, profile)| (id.clone(), profile.updated_at_ms))
                .collect();
            ids.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let keep: HashSet<String> = ids.into_iter().take(MAX_GUILDS).map(|(id, _)| id).collect();
            profiles.retain(|id, _| keep.contains(id));
        }
        if let Some(active) = self.last_active_guild_id.clone() {
            if !profiles.contains_key(&active) {
                self.last_active_guild_id = None;
            }
        }
        self.guilds = profiles;

        self.toast_timeout_ms = self
            .toast_timeout_ms
            .clamp(TOAST_TIMEOUT_MIN_MS, TOAST_TIMEOUT_MAX_MS);
        self.pinned_chat_channel_id = self
            .pinned_chat_channel_id
            .take()
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty());
        self.pinned_chat_webhook_url = self
            .pinned_chat_webhook_url
            .take()
            .map(|url| url.trim().to_string())
            .filter(|url| !url.is_empty() && valid_webhook_url(url));
        self.pinned_chat_auto_hide_sec = self.pinned_chat_auto_hide_sec.clamp(2, 60);
        self.bot_token = normalize_bot_token(self.bot_token.take());
    }

    /// Records a joined voice channel according to the active ordering mode.
    /// Returns true when the persisted slot list changed.
    pub fn record_recent_channel(&mut self, channel: SavedVoiceChannel) -> bool {
        let changed = match self.channel_order_mode {
            ChannelOrderMode::Auto => channels::insert_auto(&mut self.voice_channels, channel),
            ChannelOrderMode::Manual => channels::upsert_manual(&mut self.voice_channels, channel),
        };
        if changed {
            self.normalize();
        }
        changed
    }

    /// Swaps two slots and switches the ordering mode to manual.
    pub fn move_channel_slot(&mut self, from: usize, to: usize) -> bool {
        if !channels::swap_slots(&mut self.voice_channels, from, to) {
            return false;
        }
        self.channel_order_mode = ChannelOrderMode::Manual;
        true
    }

    pub fn set_last_active_guild(&mut self, guild_id: &str) {
        if guild_id.is_empty() {
            return;
        }
        self.last_active_guild_id = Some(guild_id.to_string());
    }

    /// Merges live `GET_CHANNELS` voice channels into the guild profile.
    pub fn merge_guild_channels(
        &mut self,
        guild_id: &str,
        guild_name: Option<&str>,
        live: &[DiscordChannelInfo],
    ) -> bool {
        if guild_id.is_empty() {
            return false;
        }
        let profile = self.guilds.entry(guild_id.to_string()).or_default();
        let changed = channels::merge_guild_channels(profile, guild_name, live);
        if changed {
            profile.updated_at_ms = now_ms();
        }
        self.set_last_active_guild(guild_id);
        changed
    }

    #[cfg(test)]
    pub fn guild(&self, guild_id: &str) -> Option<&GuildChannelConfig> {
        self.guilds.get(guild_id)
    }

    pub fn hide_guild_channel(
        &mut self,
        guild_id: &str,
        channel_id: &str,
    ) -> Result<bool, String> {
        let profile = self
            .guilds
            .get_mut(guild_id)
            .ok_or_else(|| "unknown guild".to_string())?;
        let changed = profile.hide_channel(channel_id)?;
        if changed {
            profile.updated_at_ms = now_ms();
        }
        Ok(changed)
    }

    pub fn restore_guild_channels(
        &mut self,
        guild_id: &str,
        channel_id: Option<&str>,
    ) -> Result<bool, String> {
        if guild_id.is_empty() {
            return Err("unknown guild".to_string());
        }
        let profile = self
            .guilds
            .get_mut(guild_id)
            .ok_or_else(|| "unknown guild".to_string())?;
        let changed = profile.restore_channel(channel_id)?;
        if changed {
            profile.updated_at_ms = now_ms();
        }
        Ok(changed)
    }

    pub fn reorder_guild_channel(
        &mut self,
        guild_id: &str,
        channel_id: &str,
        to_index: usize,
    ) -> Result<bool, String> {
        let profile = self
            .guilds
            .get_mut(guild_id)
            .ok_or_else(|| "unknown guild".to_string())?;
        let changed = profile.reorder_channel(channel_id, to_index)?;
        if changed {
            profile.updated_at_ms = now_ms();
        }
        Ok(changed)
    }
}

fn config_path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|dir| dir.join("config.json"))
}

/// Parses config JSON applying schema migration and normalization.
pub fn parse_config(bytes: &[u8]) -> Result<AppConfig, serde_json::Error> {
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    let source_schema_version = value
        .get("schemaVersion")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0) as u32;
    let mut config: AppConfig = serde_json::from_value(value)?;
    config.migrate(source_schema_version);
    config.normalize();
    Ok(config)
}

pub fn load_config(app: &AppHandle) -> AppConfig {
    let Some(path) = config_path(app) else {
        return AppConfig::default();
    };

    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!("[config] failed to read {}: {error}", path.display());
            }
            return AppConfig::default();
        }
    };

    match parse_config(&bytes) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("[config] invalid {}: {error}", path.display());
            AppConfig::default()
        }
    }
}

pub fn save_config(app: &AppHandle, config: &AppConfig) -> Result<(), String> {
    let path = config_path(app).ok_or_else(|| "app data directory is unavailable".to_string())?;
    let parent = path
        .parent()
        .ok_or_else(|| "config path has no parent directory".to_string())?;

    fs::create_dir_all(parent)
        .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;

    let bytes = serde_json::to_vec_pretty(config)
        .map_err(|error| format!("failed to serialize config: {error}"))?;

    fs::write(&path, bytes).map_err(|error| format!("failed to write {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{KeyChord, KeybindModifier};

    fn saved(id: &str, name: &str) -> SavedVoiceChannel {
        SavedVoiceChannel {
            id: id.to_string(),
            name: name.to_string(),
            guild_id: None,
            guild_name: None,
        }
    }

    fn info(id: &str, name: &str, position: i64) -> DiscordChannelInfo {
        DiscordChannelInfo {
            id: id.to_string(),
            name: name.to_string(),
            position,
        }
    }

    #[test]
    fn default_config_is_v4_with_default_sheet_keybinds() {
        let config = AppConfig::default();
        assert_eq!(config.schema_version, CONFIG_SCHEMA_VERSION);
        assert_eq!(config.hotkey_mode, HotkeyMode::CommandSheet);
        assert!(config.overlay_position.is_none());
        assert!(config.voice_channels.is_empty());
        assert_eq!(config.channel_order_mode, ChannelOrderMode::Auto);
        assert_eq!(
            config.keybinds.open_command_sheet,
            Some(KeyChord::new(
                &[KeybindModifier::Ctrl, KeybindModifier::Shift],
                "Space"
            ))
        );
        assert_eq!(
            config.keybinds.open_channels_sheet,
            Some(KeyChord::new(
                &[KeybindModifier::Ctrl, KeybindModifier::Shift],
                "KeyC"
            ))
        );
        assert!(config.keybinds.toggle_hud.is_some());
        assert_eq!(
            config.keybinds.open_settings,
            Some(KeyChord::new(
                &[KeybindModifier::Ctrl, KeybindModifier::Shift],
                "Comma"
            ))
        );
        assert!(config.keybinds.direct_mute.is_none());
        assert_eq!(
            config.pinned_chat_height_preset,
            PinnedChatHeightPreset::Standard
        );
    }

    #[test]
    fn v4_config_migrates_to_v7_with_phase5_defaults() {
        let legacy = r#"{
            "schemaVersion": 4,
            "overlayPosition": {"x": 900, "y": 40},
            "hotkeyMode": "both",
            "keybinds": {
                "openCommandSheet": {"modifiers": ["Ctrl", "Shift"], "key": "Space"},
                "directMute": {"modifiers": ["Alt"], "key": "Numpad5"}
            },
            "lastActiveGuildId": "900",
            "guilds": {
                "900": {
                    "guildName": "My Server",
                    "orderedChannelIds": ["111", "222"],
                    "hiddenChannelIds": ["222"],
                    "channelNames": {"111": "general", "222": "raid-2"},
                    "updatedAtMs": 1234
                }
            },
            "voiceChannels": [],
            "channelOrderMode": "manual"
        }"#;
        let config = parse_config(legacy.as_bytes()).unwrap();
        assert_eq!(config.schema_version, CONFIG_SCHEMA_VERSION);
        assert_eq!(config.schema_version, 7);
        assert_eq!(
            config.pinned_chat_height_preset,
            PinnedChatHeightPreset::Standard
        );
        assert!(config.close_sheet_on_action);
        assert!(config.notifications_enabled);
        assert!(config.notify_dms);
        assert_eq!(config.toast_timeout_ms, TOAST_TIMEOUT_DEFAULT_MS);
        assert_eq!(config.presence_override, PresenceOverride::Auto);
        assert!(config.pinned_chat_channel_id.is_none());
        assert!(config.pinned_chat_webhook_url.is_none());
        assert!(config.bot_token.is_none());
        assert!(config.keybinds.direct_chat_scroll_up.is_none());
        assert!(config.keybinds.direct_chat_scroll_down.is_none());

        // Existing data survives untouched.
        assert_eq!(
            config.overlay_position,
            Some(OverlayPosition { x: 900, y: 40 })
        );
        assert_eq!(config.hotkey_mode, HotkeyMode::Both);
        assert_eq!(
            config.keybinds.direct_mute,
            Some(KeyChord::new(&[KeybindModifier::Alt], "Numpad5"))
        );
        let profile = config.guild("900").unwrap();
        assert_eq!(
            profile.ordered_channel_ids,
            vec!["111".to_string(), "222".to_string()]
        );
        assert_eq!(profile.hidden_channel_ids, vec!["222".to_string()]);
        assert_eq!(profile.channel_names.get("111").map(String::as_str), Some("general"));
        assert_eq!(profile.updated_at_ms, 1234);
    }

    #[test]
    fn v5_config_migrates_to_v7_with_phase6_defaults() {
        let legacy = r#"{
            "schemaVersion": 5,
            "overlayPosition": {"x": 640, "y": 120},
            "hotkeyMode": "both",
            "keybinds": {
                "openCommandSheet": {"modifiers": ["Ctrl", "Shift"], "key": "Space"},
                "directMute": {"modifiers": ["Alt"], "key": "Numpad5"},
                "directSendChat": {"modifiers": ["Ctrl", "Shift"], "key": "KeyT"}
            },
            "lastActiveGuildId": "900",
            "guilds": {
                "900": {
                    "guildName": "My Server",
                    "orderedChannelIds": ["111", "222"],
                    "hiddenChannelIds": ["222"],
                    "channelNames": {"111": "general", "222": "raid-2"},
                    "updatedAtMs": 4321
                }
            },
            "voiceChannels": [],
            "channelOrderMode": "manual",
            "closeSheetOnAction": false,
            "notificationsEnabled": false,
            "notifyDms": false,
            "toastTimeoutMs": 5000,
            "presenceOverride": "quiet",
            "pinnedChatChannelId": "111",
            "pinnedChatWebhookUrl": "https://discord.com/api/webhooks/1/token",
            "pinnedChatDisplayMode": "onActivity",
            "pinnedChatAutoHideSec": 12
        }"#;
        let config = parse_config(legacy.as_bytes()).unwrap();
        assert_eq!(config.schema_version, CONFIG_SCHEMA_VERSION);
        assert_eq!(config.schema_version, 7);
        assert_eq!(
            config.pinned_chat_height_preset,
            PinnedChatHeightPreset::Standard
        );
        assert!(config.bot_token.is_none());
        assert!(config.keybinds.direct_chat_scroll_up.is_none());
        assert!(config.keybinds.direct_chat_scroll_down.is_none());

        // Existing data survives untouched.
        assert_eq!(
            config.overlay_position,
            Some(OverlayPosition { x: 640, y: 120 })
        );
        assert_eq!(config.hotkey_mode, HotkeyMode::Both);
        assert!(!config.close_sheet_on_action);
        assert_eq!(config.toast_timeout_ms, 5000);
        assert_eq!(config.presence_override, PresenceOverride::Quiet);
        assert_eq!(config.pinned_chat_channel_id.as_deref(), Some("111"));
        assert_eq!(config.pinned_chat_display_mode, PinnedChatDisplayMode::OnActivity);
        assert_eq!(config.pinned_chat_auto_hide_sec, 12);
        assert_eq!(
            config.keybinds.direct_mute,
            Some(KeyChord::new(&[KeybindModifier::Alt], "Numpad5"))
        );
        assert_eq!(
            config.keybinds.direct_send_chat,
            Some(KeyChord::new(
                &[KeybindModifier::Ctrl, KeybindModifier::Shift],
                "KeyT"
            ))
        );
        let profile = config.guild("900").unwrap();
        assert_eq!(
            profile.ordered_channel_ids,
            vec!["111".to_string(), "222".to_string()]
        );
        assert_eq!(profile.hidden_channel_ids, vec!["222".to_string()]);
        assert_eq!(profile.channel_names.get("111").map(String::as_str), Some("general"));
        assert_eq!(profile.updated_at_ms, 4321);
    }

    #[test]
    fn v6_config_migrates_to_v7_with_pinned_chat_height_defaults() {
        let legacy = r#"{
            "schemaVersion": 6,
            "overlayPosition": {"x": 300, "y": 90},
            "closeSheetOnAction": false,
            "pinnedChatChannelId": "111",
            "pinnedChatDisplayMode": "onActivity",
            "pinnedChatAutoHideSec": 14,
            "botToken": "Bot abc.def"
        }"#;
        let config = parse_config(legacy.as_bytes()).unwrap();
        assert_eq!(config.schema_version, CONFIG_SCHEMA_VERSION);
        assert_eq!(config.schema_version, 7);
        // Backward-compatible: schema v6 files have no preset and get `standard`.
        assert_eq!(
            config.pinned_chat_height_preset,
            PinnedChatHeightPreset::Standard
        );
        assert_eq!(
            config.pinned_chat_height_preset.height_px(),
            168.0,
            "standard is the 1.5x default budget"
        );
        assert_eq!(
            config.overlay_position,
            Some(OverlayPosition { x: 300, y: 90 })
        );
        assert!(!config.close_sheet_on_action);
        assert_eq!(config.pinned_chat_channel_id.as_deref(), Some("111"));
        assert_eq!(config.pinned_chat_auto_hide_sec, 14);
        assert_eq!(config.bot_token.as_deref(), Some("abc.def"));
    }

    #[test]
    fn pinned_chat_height_preset_parses_all_three_tiers() {
        let expected = [
            ("compact", PinnedChatHeightPreset::Compact, 112.0),
            ("standard", PinnedChatHeightPreset::Standard, 168.0),
            ("tall", PinnedChatHeightPreset::Tall, 216.0),
        ];
        for (label, preset, height) in expected {
            let json = format!(
                r#"{{"schemaVersion": 7, "pinnedChatHeightPreset": "{label}"}}"#
            );
            let config = parse_config(json.as_bytes()).unwrap();
            assert_eq!(config.pinned_chat_height_preset, preset);
            assert_eq!(config.pinned_chat_height_preset.height_px(), height);
        }

        let json = r#"{"schemaVersion": 7}"#;
        let config = parse_config(json.as_bytes()).unwrap();
        assert_eq!(
            config.pinned_chat_height_preset,
            PinnedChatHeightPreset::Standard
        );
    }

    #[test]
    fn bot_token_normalization_strips_prefix_and_blank() {
        let json = r#"{"schemaVersion": 5, "botToken": "  Bot abc.def.ghi  "}"#;
        let config = parse_config(json.as_bytes()).unwrap();
        assert_eq!(config.bot_token.as_deref(), Some("abc.def.ghi"));

        let json = r#"{"schemaVersion": 6, "botToken": "   "}"#;
        let config = parse_config(json.as_bytes()).unwrap();
        assert!(config.bot_token.is_none());

        let json = r#"{"schemaVersion": 6, "botToken": "abc def"}"#;
        let config = parse_config(json.as_bytes()).unwrap();
        assert!(config.bot_token.is_none());

        let json = r#"{"schemaVersion": 6, "botToken": " plain-token "}"#;
        let config = parse_config(json.as_bytes()).unwrap();
        assert_eq!(config.bot_token.as_deref(), Some("plain-token"));
    }

    #[test]
    fn phase5_config_normalizes_toast_timeout_and_pinned_fields() {
        let json = r#"{
            "schemaVersion": 5,
            "toastTimeoutMs": 999999,
            "pinnedChatChannelId": "  ",
            "pinnedChatWebhookUrl": "https://example.com/hook"
        }"#;
        let config = parse_config(json.as_bytes()).unwrap();
        assert_eq!(config.toast_timeout_ms, TOAST_TIMEOUT_MAX_MS);
        assert!(config.pinned_chat_channel_id.is_none());
        assert!(config.pinned_chat_webhook_url.is_none());

        let json = r#"{
            "schemaVersion": 5,
            "toastTimeoutMs": 1,
            "pinnedChatChannelId": " 123 ",
            "pinnedChatWebhookUrl": "https://discord.com/api/webhooks/1/token"
        }"#;
        let config = parse_config(json.as_bytes()).unwrap();
        assert_eq!(config.toast_timeout_ms, TOAST_TIMEOUT_MIN_MS);
        assert_eq!(config.pinned_chat_channel_id.as_deref(), Some("123"));
        assert_eq!(
            config.pinned_chat_webhook_url.as_deref(),
            Some("https://discord.com/api/webhooks/1/token")
        );
    }

    #[test]
    fn pinned_chat_display_mode_defaults_and_normalizes() {
        let json = r#"{
            "schemaVersion": 5,
            "pinnedChatDisplayMode": "onActivity",
            "pinnedChatAutoHideSec": 1
        }"#;
        let config = parse_config(json.as_bytes()).unwrap();
        assert_eq!(config.pinned_chat_display_mode, PinnedChatDisplayMode::OnActivity);
        assert_eq!(config.pinned_chat_auto_hide_sec, 2);

        let json = r#"{"schemaVersion": 5, "pinnedChatAutoHideSec": 99}"#;
        let config = parse_config(json.as_bytes()).unwrap();
        assert_eq!(config.pinned_chat_display_mode, PinnedChatDisplayMode::Always);
        assert_eq!(config.pinned_chat_auto_hide_sec, 60);
    }

    #[test]
    fn phase3_config_migrates_to_v4_with_defaults_and_seeded_guilds() {
        let legacy = r#"{
            "overlayPosition": {"x": 1234, "y": 56},
            "channelOrderMode": "manual",
            "voiceChannels": [
                {"id": "111", "name": "general", "guildId": "900", "guildName": "My Server"},
                {"id": "222", "name": "raid-2", "guildId": "900", "guildName": "My Server"},
                {"id": "333", "name": "solo"}
            ]
        }"#;
        let config = parse_config(legacy.as_bytes()).unwrap();
        assert_eq!(config.schema_version, CONFIG_SCHEMA_VERSION);
        assert_eq!(config.hotkey_mode, HotkeyMode::CommandSheet);
        assert_eq!(
            config.overlay_position,
            Some(OverlayPosition { x: 1234, y: 56 })
        );
        assert_eq!(config.channel_order_mode, ChannelOrderMode::Manual);
        assert!(config.keybinds.open_command_sheet.is_some());
        assert!(config.keybinds.direct_mute.is_none());

        let profile = config.guild("900").unwrap();
        assert_eq!(
            profile.ordered_channel_ids,
            vec!["111".to_string(), "222".to_string()]
        );
        assert_eq!(profile.guild_name.as_deref(), Some("My Server"));
        assert_eq!(profile.channel_names.get("111").map(String::as_str), Some("general"));
        assert!(profile.hidden_channel_ids.is_empty());
        assert_eq!(profile.updated_at_ms, 0);
        assert_eq!(config.last_active_guild_id.as_deref(), Some("900"));
        // Legacy fallback list still holds all recorded channels.
        assert_eq!(config.voice_channels.len(), 3);
    }

    #[test]
    fn present_keybinds_are_never_overwritten_and_explicit_null_stays_unbound() {
        let json = r#"{
            "schemaVersion": 3,
            "hotkeyMode": "direct_only",
            "keybinds": {
                "openCommandSheet": null,
                "directMute": {"modifiers": ["Ctrl", "Shift"], "key": "KeyM"}
            }
        }"#;
        let config = parse_config(json.as_bytes()).unwrap();
        assert_eq!(config.hotkey_mode, HotkeyMode::DirectOnly);
        assert!(config.keybinds.open_command_sheet.is_none());
        assert!(config.keybinds.open_channels_sheet.is_none());
        assert_eq!(
            config.keybinds.direct_mute,
            Some(KeyChord::new(
                &[KeybindModifier::Ctrl, KeybindModifier::Shift],
                "KeyM"
            ))
        );
    }

    #[test]
    fn newer_schema_version_is_not_downgraded() {
        let json = r#"{"schemaVersion": 9, "hotkeyMode": "both"}"#;
        let config = parse_config(json.as_bytes()).unwrap();
        assert_eq!(config.schema_version, 9);
        assert_eq!(config.hotkey_mode, HotkeyMode::Both);
    }

    #[test]
    fn corrupt_json_is_an_error_and_defaults_are_safe() {
        assert!(parse_config(b"{ not json").is_err());
        let config = parse_config(b"{}").unwrap();
        assert_eq!(config.schema_version, CONFIG_SCHEMA_VERSION);
        assert_eq!(config.hotkey_mode, HotkeyMode::CommandSheet);
        assert!(!config.normalize_breaks_defaults());
    }

    impl AppConfig {
        fn normalize_breaks_defaults(&self) -> bool {
            self.guilds.is_empty() && self.keybinds.open_command_sheet.is_none()
        }
    }

    #[test]
    fn guild_sync_hide_restore_and_reorder_round_trip() {
        let mut config = AppConfig::default();
        // Sync live channels: existing order preserved, new appended.
        assert!(config.merge_guild_channels(
            "g1",
            Some("Server"),
            &[
                info("a", "alpha", 0),
                info("b", "beta", 1),
                info("c", "gamma", 2),
            ]
        ));
        assert_eq!(
            config.guild("g1").unwrap().ordered_channel_ids,
            vec!["a".to_string(), "b".to_string(), "c".to_string()]
        );
        assert_eq!(config.last_active_guild_id.as_deref(), Some("g1"));

        // Hide the highlighted channel.
        assert!(config.hide_guild_channel("g1", "b").unwrap());
        assert!(!config.hide_guild_channel("g1", "b").unwrap());
        assert_eq!(
            config.guild("g1").unwrap().hidden_channel_ids,
            vec!["b".to_string()]
        );
        assert_eq!(
            config.hide_guild_channel("g1", "zzz"),
            Err("channel not in guild order".to_string())
        );
        assert_eq!(
            config.hide_guild_channel("nope", "a"),
            Err("unknown guild".to_string())
        );

        // Hidden ids stay in the persisted order; restore puts them back.
        assert_eq!(
            config.guild("g1").unwrap().ordered_channel_ids,
            vec!["a".to_string(), "b".to_string(), "c".to_string()]
        );

        // Live re-sync does not lose the hidden exclusion.
        config.merge_guild_channels(
            "g1",
            Some("Server"),
            &[info("a", "alpha", 0), info("b", "beta", 1), info("c", "gamma", 2)],
        );
        assert_eq!(
            config.guild("g1").unwrap().hidden_channel_ids,
            vec!["b".to_string()]
        );

        // Reorder visible channels: a moves behind c.
        assert!(config.reorder_guild_channel("g1", "a", 1).unwrap());
        assert_eq!(
            config.guild("g1").unwrap().ordered_channel_ids,
            vec!["c".to_string(), "a".to_string(), "b".to_string()]
        );

        // Restore a single channel.
        assert!(config.restore_guild_channels("g1", Some("b")).unwrap());
        assert!(config.guild("g1").unwrap().hidden_channel_ids.is_empty());
        // Idempotent restore.
        assert!(!config.restore_guild_channels("g1", Some("b")).unwrap());

        // Hide two, restore all with None.
        config.hide_guild_channel("g1", "a").unwrap();
        config.hide_guild_channel("g1", "c").unwrap();
        assert_eq!(config.guild("g1").unwrap().hidden_channel_ids.len(), 2);
        assert!(config.restore_guild_channels("g1", None).unwrap());
        assert!(config.guild("g1").unwrap().hidden_channel_ids.is_empty());
        assert_eq!(
            config.restore_guild_channels("", None),
            Err("unknown guild".to_string())
        );
    }

    #[test]
    fn merge_marks_absent_channels_hidden_and_restorable() {
        let mut config = AppConfig::default();
        config.merge_guild_channels(
            "g1",
            None,
            &[info("a", "alpha", 0), info("b", "beta", 1)],
        );
        config.merge_guild_channels("g1", None, &[info("a", "alpha", 0)]);
        let profile = config.guild("g1").unwrap();
        assert_eq!(
            profile.ordered_channel_ids,
            vec!["a".to_string(), "b".to_string()]
        );
        assert_eq!(profile.hidden_channel_ids, vec!["b".to_string()]);
        assert_eq!(profile.channel_names.get("b").map(String::as_str), Some("beta"));
    }

    #[test]
    fn auto_history_records_newest_first_and_caps_at_ten() {
        let mut config = AppConfig::default();
        for index in 0..12 {
            let id = index.to_string();
            assert!(config.record_recent_channel(saved(&id, &id)));
        }
        assert_eq!(config.voice_channels.len(), MAX_SAVED_CHANNELS);
        assert_eq!(config.voice_channels[0].id, "11");
        assert_eq!(config.voice_channels[9].id, "2");

        assert!(config.record_recent_channel(saved("5", "renamed")));
        assert_eq!(config.voice_channels.len(), MAX_SAVED_CHANNELS);
        assert_eq!(config.voice_channels[0].id, "5");
        assert_eq!(config.voice_channels[0].name, "renamed");
        assert_eq!(
            config
                .voice_channels
                .iter()
                .filter(|slot| slot.id == "5")
                .count(),
            1
        );
    }

    #[test]
    fn manual_reordering_swaps_and_switches_mode() {
        let mut config = AppConfig::default();
        for id in ["a", "b", "c"] {
            config.record_recent_channel(saved(id, id));
        }
        assert_eq!(config.channel_order_mode, ChannelOrderMode::Auto);

        assert!(config.move_channel_slot(0, 1));
        assert_eq!(config.channel_order_mode, ChannelOrderMode::Manual);
        let ids: Vec<&str> = config
            .voice_channels
            .iter()
            .map(|slot| slot.id.as_str())
            .collect();
        assert_eq!(ids, vec!["b", "c", "a"]);

        assert!(!config.move_channel_slot(0, 0));
        assert!(!config.move_channel_slot(0, 9));

        assert!(config.record_recent_channel(saved("a", "alpha")));
        let ids: Vec<&str> = config
            .voice_channels
            .iter()
            .map(|slot| slot.id.as_str())
            .collect();
        assert_eq!(ids, vec!["b", "c", "a"]);
        assert_eq!(config.voice_channels[2].name, "alpha");

        assert!(config.record_recent_channel(saved("d", "d")));
        let ids: Vec<&str> = config
            .voice_channels
            .iter()
            .map(|slot| slot.id.as_str())
            .collect();
        assert_eq!(ids, vec!["b", "c", "a", "d"]);
    }

    #[test]
    fn normalize_drops_empty_and_duplicate_ids_and_caps_guilds() {
        let mut config = AppConfig {
            overlay_position: None,
            schema_version: CONFIG_SCHEMA_VERSION,
            hotkey_mode: HotkeyMode::Both,
            keybinds: KeybindMap::default(),
            last_active_guild_id: Some("gone".to_string()),
            guilds: BTreeMap::new(),
            voice_channels: vec![
                saved("", "empty"),
                saved("a", "first"),
                saved("a", "duplicate"),
                saved("b", "b"),
            ],
            channel_order_mode: ChannelOrderMode::Auto,
            ..AppConfig::default()
        };
        for index in 0..(MAX_GUILDS + 4) {
            let mut profile = GuildChannelConfig::default();
            profile.ordered_channel_ids = vec![format!("c{index}"), format!("c{index}")];
            profile.updated_at_ms = index as u64;
            config.guilds.insert(format!("g{index}"), profile);
        }
        config.guilds.insert(
            "empty".to_string(),
            GuildChannelConfig {
                guild_name: Some("Empty".to_string()),
                ..GuildChannelConfig::default()
            },
        );
        config.normalize();
        assert!(config.guilds.len() <= MAX_GUILDS);
        assert!(!config.guilds.contains_key("empty"));
        // Newest updatedAtMs survive the LRU cap.
        assert!(config.guilds.contains_key(&format!("g{}", MAX_GUILDS + 3)));
        assert!(config.last_active_guild_id.is_none());

        let ids: Vec<&str> = config
            .voice_channels
            .iter()
            .map(|slot| slot.id.as_str())
            .collect();
        assert_eq!(ids, vec!["a", "b"]);
        assert_eq!(config.voice_channels[0].name, "first");
        // Oldest guild (g0..g3) were evicted by the LRU cap.
        assert!(!config.guilds.contains_key("g3"));
        assert_eq!(
            config.guilds.get("g4").unwrap().ordered_channel_ids,
            vec!["c4".to_string()]
        );
    }
}
