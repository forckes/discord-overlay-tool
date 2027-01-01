use std::collections::{HashMap, HashSet};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tauri::{AppHandle, Emitter};

use crate::channels::{self, DiscordChannelInfo};
use crate::command_mode::{
    accessibility_status, CommandModeRuntime, HookManager, HookShared, HookSignal, Keymap,
};
use crate::config::{
    load_config, save_config, AppConfig, GuildChannelConfig, SavedVoiceChannel,
    MAX_SAVED_CHANNELS,
};
use crate::contract::{
    AccessibilityStatus, ChannelListSource, ChannelSlot, ChannelSlotsChanged, ChannelSlotsState,
    CommandAction, CommandActionPayload, CommandModeActivity, CommandModeChanged,
    CommandModeExitReason, CommandModeState, CommandSheetChanged, DiscordChannel,
    DiscordConnectionState, DiscordVoiceState, GuildChannelsChanged, GuildChannelsView,
    GuildSettingsSummary, HookStatus, HotkeyMode, HudVisibilityChanged, KeybindAction,
    OverlaySnapshot, OverlayStatus, SettingsChanged, SettingsPatch, SettingsState,
    SettingsWindowChanged, EVENT_CHANNEL_SLOTS_CHANGED, EVENT_COMMAND_ACTION,
    EVENT_COMMAND_MODE_ACTIVITY, EVENT_COMMAND_MODE_CHANGED, EVENT_COMMAND_SHEET_CHANGED,
    EVENT_DISCORD_VOICE_CHANGED, EVENT_GUILD_CHANNELS_CHANGED, EVENT_HUD_VISIBILITY_CHANGED,
    EVENT_OVERLAY_STATUS_CHANGED, EVENT_SETTINGS_CHANGED, EVENT_SETTINGS_WINDOW_CHANGED,
};
use crate::discord::DiscordHandle;
use crate::overlay_window;

#[derive(Debug, Clone)]
struct DiscordStateInternal {
    connection: DiscordConnectionState,
    muted: bool,
    deafened: bool,
    channel: Option<DiscordChannel>,
}

pub struct Publisher {
    revision: u64,
    command_mode: CommandModeState,
    hook_status: HookStatus,
    accessibility: AccessibilityStatus,
    hud_visible: bool,
    discord: DiscordStateInternal,
    channels: GuildChannelsView,
    member_counts: HashMap<String, Option<u32>>,
    order_mode: crate::contract::ChannelOrderMode,
    hotkey_mode: HotkeyMode,
    settings_window_open: bool,
    settings_window_focused: bool,
}

pub struct AppState {
    app: AppHandle,
    publisher: Mutex<Publisher>,
    config: Mutex<AppConfig>,
    pub runtime: Arc<CommandModeRuntime>,
    pub hook: Mutex<HookManager>,
    pub hook_shared: Arc<HookShared>,
    pub hook_tx: mpsc::Sender<HookSignal>,
    pub discord: DiscordHandle,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn compile_keymap(mode: HotkeyMode, keybinds: &crate::contract::KeybindMap) -> Keymap {
    match Keymap::compile(mode, keybinds) {
        Ok(keymap) => keymap,
        Err(error) => {
            eprintln!("[keymap] invalid stored keybinds ({error}); falling back to defaults");
            Keymap::compile(HotkeyMode::CommandSheet, &Default::default()).unwrap_or_default()
        }
    }
}

fn resolve_guild_context(
    config: &AppConfig,
    discord_channel: Option<&DiscordChannel>,
) -> (Option<String>, ChannelListSource) {
    if let Some(guild_id) = discord_channel
        .and_then(|channel| channel.guild_id.clone())
        .filter(|id| !id.is_empty())
    {
        return (Some(guild_id), ChannelListSource::Live);
    }
    if let Some(guild_id) = config
        .last_active_guild_id
        .clone()
        .filter(|id| config.guilds.contains_key(id))
    {
        return (Some(guild_id), ChannelListSource::Cached);
    }
    (None, ChannelListSource::Recent)
}

fn project_channels(
    config: &AppConfig,
    counts: &HashMap<String, Option<u32>>,
    selected: u8,
    hidden_view_open: bool,
    guild_id: Option<String>,
    source: ChannelListSource,
) -> GuildChannelsView {
    match source {
        ChannelListSource::Live | ChannelListSource::Cached => {
            let guild_id = guild_id.unwrap_or_default();
            let empty = GuildChannelConfig::default();
            let profile = config.guilds.get(&guild_id).unwrap_or(&empty);
            let visible = channels::visible_slots(Some(&guild_id), profile, counts);
            let hidden = channels::hidden_slots(Some(&guild_id), profile, counts);
            let hidden_view_open = hidden_view_open && !hidden.is_empty();
            let active_len = if hidden_view_open {
                hidden.len()
            } else {
                visible.len()
            };
            GuildChannelsView {
                guild_id: Some(guild_id),
                guild_name: profile.guild_name.clone(),
                source,
                selected_index: channels::clamp_selection(selected, active_len),
                visible,
                hidden,
                hidden_view_open,
            }
        }
        ChannelListSource::Recent => {
            let visible: Vec<ChannelSlot> = config
                .voice_channels
                .iter()
                .take(MAX_SAVED_CHANNELS)
                .map(|saved| ChannelSlot {
                    id: saved.id.clone(),
                    name: saved.name.clone(),
                    guild_id: saved.guild_id.clone(),
                    guild_name: saved.guild_name.clone(),
                    member_count: counts.get(&saved.id).copied().flatten(),
                })
                .collect();
            let len = visible.len();
            GuildChannelsView {
                guild_id: None,
                guild_name: None,
                source,
                selected_index: channels::clamp_selection(selected, len),
                visible,
                hidden: Vec::new(),
                hidden_view_open: false,
            }
        }
    }
}

fn guild_channels_payload(
    revision: u64,
    view: &GuildChannelsView,
) -> GuildChannelsChanged {
    GuildChannelsChanged {
        revision,
        guild_id: view.guild_id.clone(),
        guild_name: view.guild_name.clone(),
        source: view.source,
        selected_index: view.selected_index,
        visible: view.visible.clone(),
        hidden: view.hidden.clone(),
        hidden_view_open: view.hidden_view_open,
    }
}

fn legacy_slots_payload(
    revision: u64,
    order_mode: crate::contract::ChannelOrderMode,
    view: &GuildChannelsView,
) -> ChannelSlotsChanged {
    ChannelSlotsChanged {
        revision,
        order_mode,
        selected_index: view.selected_index,
        slots: view.visible.clone(),
    }
}

impl AppState {
    pub fn new(
        app: AppHandle,
        runtime: Arc<CommandModeRuntime>,
        hook_tx: mpsc::Sender<HookSignal>,
        discord: DiscordHandle,
    ) -> Arc<Self> {
        let config = load_config(&app);
        let keymap = compile_keymap(config.hotkey_mode, &config.keybinds);
        let hook_shared = Arc::new(HookShared::new(keymap));
        let timeout_ms = runtime.timeout_ms();
        let counts = HashMap::new();
        let (guild_id, source) = resolve_guild_context(&config, None);
        let channels = project_channels(&config, &counts, 0, false, guild_id, source);
        let order_mode = config.channel_order_mode;
        let hotkey_mode = config.hotkey_mode;
        Arc::new(Self {
            app,
            publisher: Mutex::new(Publisher {
                revision: 0,
                command_mode: CommandModeState {
                    active: false,
                    channels_expanded: false,
                    timeout_ms,
                    expires_at_ms: None,
                    last_exit_reason: None,
                },
                hook_status: HookStatus::Starting,
                accessibility: accessibility_status(),
                hud_visible: false,
                discord: DiscordStateInternal {
                    connection: DiscordConnectionState::Disconnected {
                        message: "Discord worker not started".to_string(),
                    },
                    muted: false,
                    deafened: false,
                    channel: None,
                },
                channels,
                member_counts: counts,
                order_mode,
                hotkey_mode,
                settings_window_open: false,
                settings_window_focused: false,
            }),
            config: Mutex::new(config),
            runtime,
            hook: Mutex::new(HookManager::new()),
            hook_shared,
            hook_tx,
            discord,
        })
    }

    fn config_snapshot(&self) -> AppConfig {
        lock(&self.config).clone()
    }

    pub fn snapshot(&self) -> OverlaySnapshot {
        let publisher = lock(&self.publisher);
        let channels = publisher.channels.clone();
        OverlaySnapshot {
            revision: publisher.revision,
            command_mode: publisher.command_mode.clone(),
            hook_status: publisher.hook_status.clone(),
            accessibility: publisher.accessibility,
            discord: DiscordVoiceState {
                revision: publisher.revision,
                connection: publisher.discord.connection.clone(),
                muted: publisher.discord.muted,
                deafened: publisher.discord.deafened,
                channel: publisher.discord.channel.clone(),
            },
            channel_slots: ChannelSlotsState {
                order_mode: publisher.order_mode,
                selected_index: channels.selected_index,
                slots: channels.visible.clone(),
            },
            channels,
            hud_visible: publisher.hud_visible,
            hotkey_mode: publisher.hotkey_mode,
            settings_window_open: publisher.settings_window_open,
        }
    }

    fn emit_channels(&self, payloads: (GuildChannelsChanged, ChannelSlotsChanged)) {
        let _ = self
            .app
            .emit(EVENT_GUILD_CHANNELS_CHANGED, payloads.0.clone());
        let _ = self
            .app
            .emit(EVENT_CHANNEL_SLOTS_CHANGED, payloads.1.clone());
    }

    /// Recomputes the projected channel view from config + Discord state.
    /// Returns emitted payloads when anything changed.
    fn recompute_channels_locked(
        &self,
        publisher: &mut Publisher,
        config: &AppConfig,
        selected_override: Option<u8>,
        count_override: Option<(&str, Option<u32>)>,
    ) -> Option<(GuildChannelsChanged, ChannelSlotsChanged)> {
        if let Some((channel_id, member_count)) = count_override {
            publisher
                .member_counts
                .insert(channel_id.to_string(), member_count);
        }
        let (guild_id, source) = resolve_guild_context(config, publisher.discord.channel.as_ref());
        let context_changed =
            publisher.channels.guild_id != guild_id || publisher.channels.source != source;
        let selected = selected_override.unwrap_or_else(|| {
            if context_changed {
                0
            } else {
                publisher.channels.selected_index
            }
        });
        let hidden_view_open = if context_changed {
            false
        } else {
            publisher.channels.hidden_view_open
        };
        let view = project_channels(
            config,
            &publisher.member_counts,
            selected,
            hidden_view_open,
            guild_id,
            source,
        );

        // Keep the ephemeral count cache bounded to channels in the view.
        let keep: HashSet<String> = view
            .visible
            .iter()
            .chain(view.hidden.iter())
            .map(|slot| slot.id.clone())
            .collect();
        publisher.member_counts.retain(|id, _| keep.contains(id));

        if view == publisher.channels && publisher.order_mode == config.channel_order_mode {
            return None;
        }
        publisher.channels = view.clone();
        publisher.order_mode = config.channel_order_mode;
        publisher.revision = publisher.revision.wrapping_add(1);
        Some((
            guild_channels_payload(publisher.revision, &view),
            legacy_slots_payload(publisher.revision, publisher.order_mode, &view),
        ))
    }

    fn reproject(&self, config: &AppConfig, selected_override: Option<u8>) -> bool {
        let payloads = {
            let mut publisher = lock(&self.publisher);
            self.recompute_channels_locked(&mut publisher, config, selected_override, None)
        };
        match payloads {
            Some(payloads) => {
                self.emit_channels(payloads);
                true
            }
            None => false,
        }
    }

    pub fn publish_command_sheet(&self, expanded: bool) -> CommandSheetChanged {
        let payload = {
            let mut publisher = lock(&self.publisher);
            publisher.revision = publisher.revision.wrapping_add(1);
            let active = publisher.command_mode.active;
            publisher.command_mode.channels_expanded = expanded;
            if !expanded {
                publisher.channels.hidden_view_open = false;
            }
            // Write the gate under the publisher mutex before the event.
            self.hook_shared.gate.set(active, expanded);
            CommandSheetChanged {
                revision: publisher.revision,
                expanded,
            }
        };
        let _ = self.app.emit(EVENT_COMMAND_SHEET_CHANGED, payload.clone());
        payload
    }

    pub fn publish_activity(&self, expires_at_ms: u64) -> CommandModeActivity {
        let payload = {
            let mut publisher = lock(&self.publisher);
            publisher.revision = publisher.revision.wrapping_add(1);
            publisher.command_mode.expires_at_ms = Some(expires_at_ms);
            CommandModeActivity {
                revision: publisher.revision,
                expires_at_ms,
                timeout_ms: publisher.command_mode.timeout_ms,
            }
        };
        let _ = self
            .app
            .emit(EVENT_COMMAND_MODE_ACTIVITY, payload.clone());
        payload
    }

    pub fn publish_action(&self, action: CommandAction) -> CommandActionPayload {
        let payload = {
            let mut publisher = lock(&self.publisher);
            publisher.revision = publisher.revision.wrapping_add(1);
            CommandActionPayload {
                revision: publisher.revision,
                action,
            }
        };
        let _ = self.app.emit(EVENT_COMMAND_ACTION, payload.clone());
        payload
    }

    pub fn publish_status(
        &self,
        hook_status: HookStatus,
        accessibility: AccessibilityStatus,
    ) -> OverlayStatus {
        let payload = {
            let mut publisher = lock(&self.publisher);
            publisher.revision = publisher.revision.wrapping_add(1);
            publisher.hook_status = hook_status.clone();
            publisher.accessibility = accessibility;
            OverlayStatus {
                revision: publisher.revision,
                hook_status,
                accessibility,
            }
        };
        let _ = self
            .app
            .emit(EVENT_OVERLAY_STATUS_CHANGED, payload.clone());
        payload
    }

    pub fn publish_discord(
        &self,
        connection: DiscordConnectionState,
        muted: bool,
        deafened: bool,
        channel: Option<DiscordChannel>,
    ) -> DiscordVoiceState {
        let config = self.config_snapshot();
        let (payload, channels_payload) = {
            let mut publisher = lock(&self.publisher);
            publisher.revision = publisher.revision.wrapping_add(1);
            publisher.discord = DiscordStateInternal {
                connection: connection.clone(),
                muted,
                deafened,
                channel: channel.clone(),
            };
            let payload = DiscordVoiceState {
                revision: publisher.revision,
                connection,
                muted,
                deafened,
                channel,
            };
            let channels_payload =
                self.recompute_channels_locked(&mut publisher, &config, None, None);
            (payload, channels_payload)
        };
        let _ = self
            .app
            .emit(EVENT_DISCORD_VOICE_CHANGED, payload.clone());
        if let Some(channels_payload) = channels_payload {
            self.emit_channels(channels_payload);
        }
        payload
    }

    pub fn publish_hud_visibility(&self, visible: bool) -> HudVisibilityChanged {
        let payload = {
            let mut publisher = lock(&self.publisher);
            publisher.revision = publisher.revision.wrapping_add(1);
            publisher.hud_visible = visible;
            HudVisibilityChanged {
                revision: publisher.revision,
                visible,
            }
        };
        let _ = self
            .app
            .emit(EVENT_HUD_VISIBILITY_CHANGED, payload.clone());
        payload
    }

    pub fn set_hud_visible(&self, visible: bool) -> Result<(), String> {
        let result = overlay_window::set_overlay_visible(&self.app, visible)
            .map_err(|error| error.to_string());
        self.publish_hud_visibility(visible);
        result
    }

    pub fn toggle_hud(&self) {
        if self.runtime.is_active() {
            self.exit_command_mode(CommandModeExitReason::Hide);
            return;
        }
        let visible = self.snapshot().hud_visible;
        if let Err(error) = self.set_hud_visible(!visible) {
            eprintln!("[command-mode] failed to toggle HUD: {error}");
        }
    }

    fn apply_overlay_size(&self, expanded: bool) {
        let anchor = lock(&self.config).overlay_position;
        if let Err(error) = overlay_window::set_overlay_expanded(&self.app, expanded, anchor) {
            eprintln!("[overlay] failed to resize overlay: {error}");
        }
    }

    /// Queries `GET_CHANNEL` for every visible channel so member counts stay
    /// accurate.
    pub fn refresh_visible_member_counts(&self) {
        let ids: Vec<String> = {
            let publisher = lock(&self.publisher);
            publisher
                .channels
                .visible
                .iter()
                .map(|slot| slot.id.clone())
                .collect()
        };
        if ids.is_empty() {
            return;
        }
        self.discord.refresh_channels(ids);
    }

    /// Sends `GET_CHANNELS` for the current live guild (or last active guild).
    pub fn sync_guild_channels(&self) {
        let guild_id = {
            let publisher = lock(&self.publisher);
            publisher
                .channels
                .guild_id
                .clone()
                .filter(|_| publisher.channels.source != ChannelListSource::Recent)
                .or_else(|| {
                    publisher
                        .discord
                        .channel
                        .as_ref()
                        .and_then(|channel| channel.guild_id.clone())
                })
                .or_else(|| lock(&self.config).last_active_guild_id.clone())
        };
        if let Some(guild_id) = guild_id {
            self.discord.sync_guild_channels(guild_id);
        }
    }

    pub fn channels_expanded(&self) -> bool {
        lock(&self.publisher).command_mode.channels_expanded
    }

    pub fn channel_id_at(&self, index: u8) -> Option<String> {
        let publisher = lock(&self.publisher);
        publisher
            .channels
            .visible
            .get(index as usize)
            .map(|slot| slot.id.clone())
    }

    /// Opens (and focuses) the settings window; always exits Command Mode.
    pub fn open_settings(&self) -> Result<(), String> {
        crate::settings_window::open(&self.app, self)
    }

    pub fn channels_view(&self) -> GuildChannelsView {
        lock(&self.publisher).channels.clone()
    }

    pub fn hidden_view_open(&self) -> bool {
        lock(&self.publisher).channels.hidden_view_open
    }

    pub fn set_channels_expanded(&self, expanded: bool) -> bool {
        {
            let publisher = lock(&self.publisher);
            if publisher.command_mode.channels_expanded == expanded {
                return false;
            }
        }
        self.publish_command_sheet(expanded);
        self.apply_overlay_size(expanded);
        if expanded {
            self.refresh_visible_member_counts();
            self.sync_guild_channels();
        } else {
            let config = self.config_snapshot();
            self.reproject(&config, None);
        }
        true
    }

    pub fn toggle_hidden_view(&self) -> bool {
        let payload = {
            let mut publisher = lock(&self.publisher);
            if publisher.channels.hidden.is_empty() {
                publisher.channels.hidden_view_open = false;
                None
            } else {
                publisher.channels.hidden_view_open = !publisher.channels.hidden_view_open;
                publisher.channels.selected_index = 0;
                publisher.revision = publisher.revision.wrapping_add(1);
                let view = publisher.channels.clone();
                Some((
                    guild_channels_payload(publisher.revision, &view),
                    legacy_slots_payload(publisher.revision, publisher.order_mode, &view),
                ))
            }
        };
        match payload {
            Some(payloads) => {
                self.emit_channels(payloads);
                true
            }
            None => false,
        }
    }

    pub fn enter_command_mode(&self, expanded: bool, expires_at_ms: u64) {
        if !self.snapshot().hud_visible {
            if let Err(error) = self.set_hud_visible(true) {
                eprintln!("[command-mode] failed to show HUD: {error}");
            }
        }
        let config = self.config_snapshot();
        // Reset selection to the first slot before activating.
        let selected_payloads = {
            let mut publisher = lock(&self.publisher);
            let selected_override = if publisher.channels.selected_index != 0 || publisher.channels.hidden_view_open
            {
                publisher.channels.hidden_view_open = false;
                Some(0)
            } else {
                None
            };
            self.recompute_channels_locked(&mut publisher, &config, selected_override, None)
        };
        {
            let mut publisher = lock(&self.publisher);
            publisher.revision = publisher.revision.wrapping_add(1);
            publisher.command_mode.active = true;
            publisher.command_mode.channels_expanded = expanded;
            publisher.command_mode.expires_at_ms = Some(expires_at_ms);
            publisher.command_mode.last_exit_reason = None;
            // Publish the gate under the same lock before the event.
            self.hook_shared.gate.set(true, expanded);
            let timeout_ms = publisher.command_mode.timeout_ms;
            let payload = CommandModeChanged {
                revision: publisher.revision,
                active: true,
                channels_expanded: expanded,
                reason: None,
                timeout_ms,
                expires_at_ms: Some(expires_at_ms),
            };
            let _ = self.app.emit(EVENT_COMMAND_MODE_CHANGED, payload);
        }
        if let Some(payloads) = selected_payloads {
            self.emit_channels(payloads);
        }
        self.apply_overlay_size(expanded);
        self.refresh_visible_member_counts();
        if expanded {
            self.sync_guild_channels();
        }
    }

    pub fn exit_command_mode(&self, reason: CommandModeExitReason) {
        self.runtime.deactivate();
        if reason == CommandModeExitReason::Hide {
            if let Err(error) = self.set_hud_visible(false) {
                eprintln!("[command-mode] failed to hide HUD: {error}");
            }
        }
        let had_hidden_view = {
            let mut publisher = lock(&self.publisher);
            let had_hidden_view = publisher.channels.hidden_view_open;
            publisher.revision = publisher.revision.wrapping_add(1);
            publisher.command_mode.active = false;
            publisher.command_mode.channels_expanded = false;
            publisher.command_mode.expires_at_ms = None;
            publisher.command_mode.last_exit_reason = Some(reason);
            publisher.channels.hidden_view_open = false;
            // Publish the gate under the same lock before the event.
            self.hook_shared.gate.set(false, false);
            let timeout_ms = publisher.command_mode.timeout_ms;
            let payload = CommandModeChanged {
                revision: publisher.revision,
                active: false,
                channels_expanded: false,
                reason: Some(reason),
                timeout_ms,
                expires_at_ms: None,
            };
            let _ = self.app.emit(EVENT_COMMAND_MODE_CHANGED, payload);
            had_hidden_view
        };
        if had_hidden_view {
            let config = self.config_snapshot();
            self.reproject(&config, None);
        }
        self.apply_overlay_size(false);
    }

    /// Atomically resolves the highlighted visible channel as
    /// `(channel_id, guild_id, name)` under one publisher lock.
    pub fn highlighted_channel(&self) -> Option<(String, Option<String>, String)> {
        let publisher = lock(&self.publisher);
        publisher
            .channels
            .visible
            .get(publisher.channels.selected_index as usize)
            .map(|slot| (slot.id.clone(), slot.guild_id.clone(), slot.name.clone()))
    }

    /// Resolves the highlighted hidden channel in the restore sub-view.
    pub fn highlighted_hidden_channel(&self) -> Option<(String, Option<String>, String)> {
        let publisher = lock(&self.publisher);
        if !publisher.channels.hidden_view_open {
            return None;
        }
        publisher
            .channels
            .hidden
            .get(publisher.channels.selected_index as usize)
            .map(|slot| (slot.id.clone(), slot.guild_id.clone(), slot.name.clone()))
    }

    /// Records a joined channel for the legacy fallback list and updates the
    /// active guild pointer + member count.
    pub fn record_joined_channel(&self, channel: SavedVoiceChannel, member_count: Option<u32>) {
        let (config_snapshot, channel_id) = {
            let mut config = lock(&self.config);
            let changed = config.record_recent_channel(channel.clone());
            let previous_guild = config.last_active_guild_id.clone();
            if let Some(guild_id) = channel.guild_id.clone().filter(|id| !id.is_empty()) {
                config.set_last_active_guild(&guild_id);
            }
            let pointer_changed = previous_guild != config.last_active_guild_id;
            if changed || pointer_changed {
                if let Err(error) = save_config(&self.app, &config) {
                    eprintln!("[config] failed to persist channels: {error}");
                }
            }
            (config.clone(), channel.id.clone())
        };
        let payloads = {
            let mut publisher = lock(&self.publisher);
            self.recompute_channels_locked(
                &mut publisher,
                &config_snapshot,
                None,
                Some((channel_id.as_str(), member_count)),
            )
        };
        if let Some(payloads) = payloads {
            self.emit_channels(payloads);
        }
    }

    /// Updates an ephemeral member count for a projected slot (no persistence).
    pub fn set_channel_member_count(&self, channel_id: &str, member_count: u32) {
        let payloads = {
            let mut publisher = lock(&self.publisher);
            let in_visible = publisher
                .channels
                .visible
                .iter()
                .any(|slot| slot.id == channel_id);
            let in_hidden = publisher
                .channels
                .hidden
                .iter()
                .any(|slot| slot.id == channel_id);
            if !in_visible && !in_hidden {
                publisher
                    .member_counts
                    .insert(channel_id.to_string(), Some(member_count));
                return;
            }
            if publisher.member_counts.get(channel_id).copied().flatten() == Some(member_count) {
                return;
            }
            publisher
                .member_counts
                .insert(channel_id.to_string(), Some(member_count));
            for slot in publisher.channels.visible.iter_mut() {
                if slot.id == channel_id {
                    slot.member_count = Some(member_count);
                }
            }
            for slot in publisher.channels.hidden.iter_mut() {
                if slot.id == channel_id {
                    slot.member_count = Some(member_count);
                }
            }
            publisher.revision = publisher.revision.wrapping_add(1);
            let view = publisher.channels.clone();
            Some((
                guild_channels_payload(publisher.revision, &view),
                legacy_slots_payload(publisher.revision, publisher.order_mode, &view),
            ))
        };
        if let Some(payloads) = payloads {
            self.emit_channels(payloads);
        }
    }

    pub fn move_selection(&self, delta: i8) -> bool {
        let payload = {
            let mut publisher = lock(&self.publisher);
            let len = if publisher.channels.hidden_view_open {
                publisher.channels.hidden.len()
            } else {
                publisher.channels.visible.len()
            };
            let next = channels::step_selection(publisher.channels.selected_index, delta, len);
            if next == publisher.channels.selected_index {
                return false;
            }
            publisher.channels.selected_index = next;
            publisher.revision = publisher.revision.wrapping_add(1);
            let view = publisher.channels.clone();
            (
                guild_channels_payload(publisher.revision, &view),
                legacy_slots_payload(publisher.revision, publisher.order_mode, &view),
            )
        };
        self.emit_channels(payload);
        true
    }

    /// Shift+Up/Down: reorders the highlighted channel in the guild profile.
    pub fn swap_selection(&self, delta: i8) -> bool {
        let view = self.channels_view();
        if view.hidden_view_open {
            return false;
        }
        let Some(slot) = view.visible.get(view.selected_index as usize) else {
            return false;
        };
        let target_i = view.selected_index as i32 + delta as i32;
        if target_i < 0 || target_i as usize >= view.visible.len() {
            return false;
        }
        let target = target_i as u8;
        if let Some(guild_id) = view.guild_id.clone() {
            self.reorder_internal(Some(&guild_id), &slot.id, target as usize, Some(target))
                .is_ok()
        } else {
            self.reorder_internal(None, &slot.id, target as usize, Some(target))
                .is_ok()
        }
    }

    fn reorder_internal(
        &self,
        guild_id: Option<&str>,
        channel_id: &str,
        to_index: usize,
        selected_override: Option<u8>,
    ) -> Result<bool, String> {
        let config_snapshot = {
            let mut config = lock(&self.config);
            let changed = match guild_id {
                Some(guild_id) => config.reorder_guild_channel(guild_id, channel_id, to_index)?,
                None => {
                    let from = config
                        .voice_channels
                        .iter()
                        .position(|slot| slot.id == channel_id)
                        .ok_or_else(|| "channel not in guild order".to_string())?;
                    let to = to_index.min(config.voice_channels.len().saturating_sub(1));
                    config.move_channel_slot(from, to)
                }
            };
            if changed {
                if let Err(error) = save_config(&self.app, &config) {
                    eprintln!("[config] failed to persist channel order: {error}");
                }
            }
            config.clone()
        };
        self.reproject(&config_snapshot, selected_override);
        Ok(true)
    }

    /// Hides the highlighted visible channel in the current guild profile.
    pub fn hide_highlighted_channel(&self) -> Result<Option<String>, String> {
        let view = self.channels_view();
        if view.source == ChannelListSource::Recent {
            return Ok(None);
        }
        let Some(guild_id) = view.guild_id.clone() else {
            return Ok(None);
        };
        let Some(slot) = view.visible.get(view.selected_index as usize) else {
            return Ok(None);
        };
        let channel_id = slot.id.clone();
        let snapshot = {
            let mut config = lock(&self.config);
            config.hide_guild_channel(&guild_id, &channel_id)?;
            if let Err(error) = save_config(&self.app, &config) {
                eprintln!("[config] failed to persist hidden channel: {error}");
            }
            config.clone()
        };
        self.reproject(&snapshot, None);
        self.publish_settings_changed();
        Ok(Some(channel_id))
    }

    /// Restores one hidden channel (or all when `channel_id` is None) in the
    /// guild profile.
    pub fn restore_guild_channels(
        &self,
        guild_id: Option<&str>,
        channel_id: Option<&str>,
    ) -> Result<(), String> {
        let guild_id = match guild_id {
            Some(id) if !id.is_empty() => id.to_string(),
            _ => {
                let view = self.channels_view();
                view.guild_id
                    .ok_or_else(|| "unknown guild".to_string())?
            }
        };
        let snapshot = {
            let mut config = lock(&self.config);
            config.restore_guild_channels(&guild_id, channel_id)?;
            if let Err(error) = save_config(&self.app, &config) {
                eprintln!("[config] failed to persist restored channel: {error}");
            }
            config.clone()
        };
        self.reproject(&snapshot, None);
        self.publish_settings_changed();
        Ok(())
    }

    pub fn restore_highlighted_hidden_channel(&self) -> Result<Option<String>, String> {
        let Some((channel_id, guild_id, _)) = self.highlighted_hidden_channel() else {
            return Ok(None);
        };
        self.restore_guild_channels(guild_id.as_deref(), Some(&channel_id))?;
        Ok(Some(channel_id))
    }

    /// Merges live `GET_CHANNELS` voice channels into the guild profile and
    /// re-projects the view.
    pub fn apply_guild_channels(
        &self,
        guild_id: &str,
        guild_name: Option<&str>,
        live: &[DiscordChannelInfo],
    ) {
        if guild_id.is_empty() {
            return;
        }
        let config_snapshot = {
            let mut config = lock(&self.config);
            let changed = config.merge_guild_channels(guild_id, guild_name, live);
            let pointer_changed = config.last_active_guild_id.as_deref() != Some(guild_id);
            if changed || pointer_changed {
                if let Err(error) = save_config(&self.app, &config) {
                    eprintln!("[config] failed to persist guild channels: {error}");
                }
            }
            config.clone()
        };
        self.reproject(&config_snapshot, None);
    }

    pub fn saved_channel(&self, channel_id: &str) -> Option<SavedVoiceChannel> {
        lock(&self.config)
            .voice_channels
            .iter()
            .find(|channel| channel.id == channel_id)
            .cloned()
    }

    // ---- Settings ------------------------------------------------

    fn settings_state_from(&self, revision: u64, publisher: &Publisher, config: &AppConfig) -> SettingsState {
        let guilds = config
            .guilds
            .iter()
            .map(|(guild_id, profile)| {
                let hidden: HashSet<&str> = profile
                    .hidden_channel_ids
                    .iter()
                    .map(String::as_str)
                    .collect();
                let visible_count = profile
                    .ordered_channel_ids
                    .iter()
                    .filter(|id| !hidden.contains(id.as_str()))
                    .count() as u32;
                GuildSettingsSummary {
                    guild_id: guild_id.clone(),
                    guild_name: profile.guild_name.clone(),
                    channel_count: visible_count,
                    hidden_count: profile.hidden_channel_ids.len() as u32,
                }
            })
            .collect();
        SettingsState {
            revision,
            hotkey_mode: publisher.hotkey_mode,
            keybinds: config.keybinds.clone(),
            accessibility: publisher.accessibility,
            hook_status: publisher.hook_status.clone(),
            discord_connected: matches!(
                publisher.discord.connection,
                DiscordConnectionState::Connected
            ),
            last_active_guild_id: config.last_active_guild_id.clone(),
            guilds,
        }
    }

    pub fn settings_state(&self) -> SettingsState {
        let config = self.config_snapshot();
        let publisher = lock(&self.publisher);
        self.settings_state_from(publisher.revision, &publisher, &config)
    }

    fn publish_settings_changed(&self) -> SettingsState {
        let config = self.config_snapshot();
        let payload = {
            let mut publisher = lock(&self.publisher);
            publisher.revision = publisher.revision.wrapping_add(1);
            let state =
                self.settings_state_from(publisher.revision, &publisher, &config);
            SettingsChanged {
                revision: publisher.revision,
                state,
            }
        };
        let _ = self
            .app
            .emit(EVENT_SETTINGS_CHANGED, payload.clone());
        payload.state
    }

    /// Validates, persists, and hot-swaps the keymap without restarting the hook.
    pub fn save_settings(&self, patch: SettingsPatch) -> Result<SettingsState, String> {
        let candidate = {
            let config = lock(&self.config);
            let mut candidate = config.clone();
            if let Some(mode) = patch.hotkey_mode {
                candidate.hotkey_mode = mode;
            }
            if let Some(keybinds) = patch.keybinds {
                let mut normalized = keybinds;
                for action in KeybindAction::ALL {
                    if let Some(chord) = normalized.get(action).cloned() {
                        normalized.set(action, Some(chord.normalized()));
                    }
                }
                candidate.keybinds = normalized;
            }
            candidate
        };

        // Validation happens before anything is persisted or swapped.
        let compiled = Keymap::compile(candidate.hotkey_mode, &candidate.keybinds)?;

        let hotkey_mode = {
            let mut config = lock(&self.config);
            save_config(&self.app, &candidate)?;
            *config = candidate;
            config.normalize();
            config.hotkey_mode
        };

        self.hook_shared.set_keymap(compiled);
        {
            let mut publisher = lock(&self.publisher);
            publisher.hotkey_mode = hotkey_mode;
        }
        Ok(self.publish_settings_changed())
    }

    pub fn hide_guild_channel(
        &self,
        guild_id: &str,
        channel_id: &str,
    ) -> Result<SettingsState, String> {
        let config_snapshot = {
            let mut config = lock(&self.config);
            config.hide_guild_channel(guild_id, channel_id)?;
            save_config(&self.app, &config)?;
            config.clone()
        };
        self.reproject(&config_snapshot, None);
        Ok(self.publish_settings_changed())
    }

    pub fn restore_guild_channels_cmd(
        &self,
        guild_id: &str,
        channel_id: Option<String>,
    ) -> Result<SettingsState, String> {
        let config_snapshot = {
            let mut config = lock(&self.config);
            config.restore_guild_channels(guild_id, channel_id.as_deref())?;
            save_config(&self.app, &config)?;
            config.clone()
        };
        self.reproject(&config_snapshot, None);
        Ok(self.publish_settings_changed())
    }

    pub fn reorder_guild_channel_cmd(
        &self,
        guild_id: &str,
        channel_id: &str,
        to_index: u32,
    ) -> Result<SettingsState, String> {
        let selected_override = {
            let publisher = lock(&self.publisher);
            publisher
                .channels
                .visible
                .get(publisher.channels.selected_index as usize)
                .filter(|slot| slot.id == channel_id)
                .map(|_| to_index.min(u8::MAX as u32) as u8)
        };
        let config_snapshot = {
            let mut config = lock(&self.config);
            config.reorder_guild_channel(guild_id, channel_id, to_index as usize)?;
            save_config(&self.app, &config)?;
            config.clone()
        };
        self.reproject(&config_snapshot, selected_override);
        Ok(self.publish_settings_changed())
    }

    // ---- Settings window state / suspension ----------------------

    pub fn set_settings_window(&self, open: bool, focused: bool) {
        let payload = {
            let mut publisher = lock(&self.publisher);
            publisher.revision = publisher.revision.wrapping_add(1);
            publisher.settings_window_open = open;
            publisher.settings_window_focused = focused;
            SettingsWindowChanged {
                revision: publisher.revision,
                open,
                focused,
            }
        };
        let _ = self
            .app
            .emit(EVENT_SETTINGS_WINDOW_CHANGED, payload);
    }

    /// True while the settings window is open; used for suspension checks.
    pub fn set_suspended(&self, suspended: bool) {
        self.hook_shared.set_suspended(suspended);
        if suspended && self.runtime.is_active() {
            self.exit_command_mode(CommandModeExitReason::Suspended);
        }
    }

    pub fn move_overlay(&self, dx: i32, dy: i32) -> Result<(), String> {
        let position =
            overlay_window::move_overlay(&self.app, dx, dy).map_err(|error| error.to_string())?;
        let mut config = lock(&self.config);
        config.overlay_position = Some(position);
        if let Err(error) = save_config(&self.app, &config) {
            eprintln!("[config] failed to persist position: {error}");
        }
        Ok(())
    }

    /// Releases Command Mode and stops the hook from swallowing input.
    /// Safe to call multiple times and from the main event loop on exit.
    pub fn shutdown(&self) {
        if self.runtime.deactivate() {
            self.exit_command_mode(CommandModeExitReason::Shutdown);
        } else {
            self.hook_shared.gate.set(false, false);
        }
        {
            let mut hook = lock(&self.hook);
            hook.running = false;
        }
        self.discord.shutdown();
        // rdev 0.5.3 has no unlisten API. Deactivating the runtime makes the
        // callback pass events through immediately; process exit tears down
        // the OS hook.
    }
}
