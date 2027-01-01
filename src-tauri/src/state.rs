use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Emitter};

use crate::channels::{self, DiscordChannelInfo};
use crate::command_mode::{
    accessibility_status, CommandModeRuntime, HookContextFlags, HookManager, HookShared,
    HookSignal, Keymap,
};
use crate::config::{
    load_config, save_config, valid_webhook_url, AppConfig, GuildChannelConfig, SavedVoiceChannel,
    MAX_SAVED_CHANNELS,
};
use crate::contract::{
    AccessibilityStatus, BotTokenSource, ChannelListSource, ChannelSlot, ChannelSlotsChanged,
    ChannelSlotsState, ChatMessage, CommandAction, CommandActionPayload, CommandModeActivity,
    CommandModeChanged, CommandModeExitReason, CommandModeState, CommandSheetChanged,
    DiscordChannel, DiscordConnectionState, DiscordVoiceState, GuildChannelsChanged,
    GuildChannelsView, GuildSettingsSummary, HookStatus, HotkeyMode, HudVisibilityChanged,
    KeybindAction, MessageBadges, MessageSendError, MessageSendErrorCode,
    MessageSendResultPayload, MessageToast, MessageToastChanged, MiniChatChanged,
    MiniChatUnavailable, MiniChatView, OverlaySnapshot, OverlayStatus, PinnedChatDisplayMode,
    PresenceChanged, PresenceOverride, PresenceSource, PresenceState, PresenceStatus,
    SendCapability, SendRoute, SettingsChanged, SettingsPatch, SettingsState,
    SettingsWindowChanged, TextInputChanged, TextInputMode, VoiceParticipantView,
    BOT_TOKEN_MISSING_MESSAGE, EVENT_CHANNEL_SLOTS_CHANGED, EVENT_COMMAND_ACTION,
    EVENT_COMMAND_MODE_ACTIVITY, EVENT_COMMAND_MODE_CHANGED, EVENT_COMMAND_SHEET_CHANGED,
    EVENT_DISCORD_VOICE_CHANGED, EVENT_GUILD_CHANNELS_CHANGED, EVENT_HUD_VISIBILITY_CHANGED,
    EVENT_MESSAGE_SEND_RESULT, EVENT_MESSAGE_TOAST_CHANGED, EVENT_MINI_CHAT_CHANGED,
    EVENT_OVERLAY_STATUS_CHANGED, EVENT_PRESENCE_CHANGED, EVENT_SETTINGS_CHANGED,
    EVENT_SETTINGS_WINDOW_CHANGED, EVENT_TEXT_INPUT_CHANGED, MINI_CHAT_VISIBLE_MESSAGES,
    TEXT_INPUT_HARD_MAX_MS, TEXT_INPUT_INACTIVITY_TIMEOUT_MS, TOAST_PENDING_CAP,
};
use crate::discord::messages::{self, MessageStore};
use crate::discord::send::{validate_content, SendMessageRequest, SentMessage};
use crate::discord::DiscordHandle;
use crate::overlay_window;

const DEDUPE_CAP: usize = 256;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
struct CurrentUser {
    id: String,
    name: String,
    avatar_url: Option<String>,
}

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
    toast: Option<MessageToast>,
    toast_pending: VecDeque<ChatMessage>,
    messages: MessageStore,
    presence: PresenceState,
    text_input: TextInputMode,
    dedupe: HashSet<String>,
    dedupe_order: VecDeque<String>,
    known_channel_guilds: HashMap<String, Option<String>>,
    pinned_channel_id: Option<String>,
    pinned_chat_visible_until_ms: Option<u64>,
    last_send_error: Option<MessageSendError>,
    message_stream_available: bool,
    stream_unavailable_reason: Option<String>,
    granted_scopes: Vec<String>,
    current_user: Option<CurrentUser>,
    text_input_inactivity_deadline_ms: Option<u64>,
    text_input_hard_deadline_ms: Option<u64>,
    text_input_window_focused: bool,
    voice_participants: Vec<VoiceParticipantView>,
    voice_member_count: usize,
}

/// Event emitter abstraction. Live builds hold the real `AppHandle`; unit
/// tests hold `None` and record emitted payloads instead.
#[derive(Clone)]
struct EventSink {
    app: Option<AppHandle>,
    #[cfg(test)]
    recorded: Arc<Mutex<Vec<(String, serde_json::Value)>>>,
}

impl EventSink {
    fn live(app: AppHandle) -> Self {
        Self {
            app: Some(app),
            #[cfg(test)]
            recorded: Arc::new(Mutex::new(Vec::new())),
        }
    }

    #[cfg(test)]
    fn test() -> Self {
        Self {
            app: None,
            recorded: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn handle(&self) -> Option<&AppHandle> {
        self.app.as_ref()
    }

    #[allow(clippy::unnecessary_wraps)]
    fn emit<S: serde::Serialize + Clone>(&self, event: &str, payload: S) -> Result<(), String> {
        if let Some(app) = &self.app {
            return app.emit(event, payload).map_err(|error| error.to_string());
        }
        #[cfg(test)]
        {
            let value = serde_json::to_value(&payload).unwrap_or(serde_json::Value::Null);
            lock(&self.recorded).push((event.to_string(), value));
            Ok(())
        }
        #[cfg(not(test))]
        {
            let _ = payload;
            Err("app handle is unavailable".to_string())
        }
    }

    #[cfg(test)]
    fn take_recorded(&self) -> Vec<(String, serde_json::Value)> {
        std::mem::take(&mut *lock(&self.recorded))
    }
}

pub struct AppState {
    app: EventSink,
    publisher: Mutex<Publisher>,
    config: Mutex<AppConfig>,
    pub runtime: Arc<CommandModeRuntime>,
    pub hook: Mutex<HookManager>,
    pub hook_shared: Arc<HookShared>,
    pub hook_tx: mpsc::Sender<HookSignal>,
    pub discord: DiscordHandle,
    send_nonce: AtomicU64,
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

fn channel_meta_in(
    publisher: &Publisher,
    channel_id: &str,
) -> (Option<String>, Option<String>, bool) {
    for slot in publisher
        .channels
        .visible
        .iter()
        .chain(publisher.channels.hidden.iter())
    {
        if slot.id == channel_id {
            let is_dm = slot
                .guild_id
                .as_deref()
                .map(|id| id.is_empty())
                .unwrap_or(true);
            return (Some(slot.name.clone()), slot.guild_name.clone(), is_dm);
        }
    }
    if let Some(guild) = publisher.known_channel_guilds.get(channel_id) {
        return (None, None, guild.is_none());
    }
    if let Some(last) = publisher
        .messages
        .channel_messages(channel_id)
        .and_then(|messages| messages.back())
    {
        return (None, None, last.is_dm);
    }
    (None, None, false)
}

fn route_for(config: &AppConfig, is_dm: bool) -> SendRoute {
    if !is_dm && config.pinned_chat_webhook_url.is_some() {
        SendRoute::Webhook
    } else {
        SendRoute::Rest
    }
}

fn send_capability_for(
    publisher: &Publisher,
    config: &AppConfig,
    pinned_channel: Option<&str>,
    has_bot_token: bool,
) -> SendCapability {
    let Some(channel_id) = pinned_channel else {
        return SendCapability::NotConfigured;
    };
    let (_, _, is_dm) = channel_meta_in(publisher, channel_id);
    if route_for(config, is_dm) == SendRoute::Rest && !has_bot_token {
        return SendCapability::NotConfigured;
    }
    if !matches!(publisher.discord.connection, DiscordConnectionState::Connected) {
        return SendCapability::DiscordDisconnected;
    }
    if let Some(error) = &publisher.last_send_error {
        if matches!(
            error.code,
            MessageSendErrorCode::MissingScope | MessageSendErrorCode::Unauthorized
        ) {
            return SendCapability::MissingScope;
        }
    }
    SendCapability::Ready
}

fn discord_voice_state(publisher: &Publisher) -> DiscordVoiceState {
    DiscordVoiceState {
        revision: publisher.revision,
        connection: publisher.discord.connection.clone(),
        muted: publisher.discord.muted,
        deafened: publisher.discord.deafened,
        channel: publisher.discord.channel.clone(),
        voice_participants: publisher.voice_participants.clone(),
        voice_member_count: publisher.voice_member_count,
    }
}

/// The 28 px speaker strip is reserved whenever a voice channel is connected.
fn voice_strip_visible(publisher: &Publisher) -> bool {
    matches!(publisher.discord.connection, DiscordConnectionState::Connected)
        && publisher.discord.channel.is_some()
}

fn build_toast(
    publisher: &Publisher,
    message: &ChatMessage,
    now: u64,
    config: &AppConfig,
) -> MessageToast {
    let (channel_name, guild_name, _) = channel_meta_in(publisher, &message.channel_id);
    MessageToast {
        message: message.clone(),
        channel_name,
        guild_name,
        expires_at_ms: Some(now.saturating_add(config.toast_timeout_ms)),
        expanded: false,
        reply_allowed: true,
    }
}

/// Clears the active toast and presents the next pending toast (unless
/// notifications are suppressed). Caller bumps the revision and emits.
fn promote_next_pending(publisher: &mut Publisher, config: &AppConfig, now: u64) {
    publisher.toast = None;
    if publisher.presence.notifications_suppressed {
        return;
    }
    if let Some(next) = publisher.toast_pending.pop_front() {
        let toast = build_toast(publisher, &next, now, config);
        publisher.toast = Some(toast);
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
        Self::with_parts(EventSink::live(app), config, runtime, hook_tx, discord)
    }

    fn with_parts(
        app: EventSink,
        config: AppConfig,
        runtime: Arc<CommandModeRuntime>,
        hook_tx: mpsc::Sender<HookSignal>,
        discord: DiscordHandle,
    ) -> Arc<Self> {
        let keymap = compile_keymap(config.hotkey_mode, &config.keybinds);
        let hook_shared = Arc::new(HookShared::new(keymap));
        let timeout_ms = runtime.timeout_ms();
        let counts = HashMap::new();
        let (guild_id, source) = resolve_guild_context(&config, None);
        let channels = project_channels(&config, &counts, 0, false, guild_id, source);
        let order_mode = config.channel_order_mode;
        let hotkey_mode = config.hotkey_mode;
        let pinned_channel_id = config.pinned_chat_channel_id.clone();
        let presence = PresenceState {
            status: PresenceStatus::Unknown,
            source: PresenceSource::Unknown,
            notifications_suppressed: config.presence_override == PresenceOverride::Quiet,
            updated_at_ms: 0,
        };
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
                toast: None,
                toast_pending: VecDeque::new(),
                messages: MessageStore::new(),
                presence,
                text_input: TextInputMode::None,
                dedupe: HashSet::new(),
                dedupe_order: VecDeque::new(),
                known_channel_guilds: HashMap::new(),
                pinned_channel_id,
                pinned_chat_visible_until_ms: None,
                last_send_error: None,
                message_stream_available: false,
                stream_unavailable_reason: None,
                granted_scopes: Vec::new(),
                current_user: None,
                text_input_inactivity_deadline_ms: None,
                text_input_hard_deadline_ms: None,
                text_input_window_focused: false,
                voice_participants: Vec::new(),
                voice_member_count: 0,
            }),
            config: Mutex::new(config),
            runtime,
            hook: Mutex::new(HookManager::new()),
            hook_shared,
            hook_tx,
            discord,
            send_nonce: AtomicU64::new(1),
        })
    }

    fn app_handle(&self) -> Option<&AppHandle> {
        self.app.handle()
    }

    fn persist_config(&self, config: &AppConfig) -> Result<(), String> {
        match self.app.handle() {
            Some(app) => save_config(app, config),
            None => Ok(()),
        }
    }

    /// Effective bot token (`config` wins over `DISCORD_BOT_TOKEN`), never
    /// serialized to the frontend.
    pub fn bot_token(&self) -> Option<String> {
        let config_token = lock(&self.config).bot_token.clone();
        let env_token = crate::discord::env::env_bot_token();
        crate::discord::env::resolve_bot_token(config_token.as_deref(), env_token.as_deref())
            .map(|(token, _)| token)
    }

    pub fn has_bot_token(&self) -> bool {
        let config_token = lock(&self.config).bot_token.clone();
        if config_token.is_some() {
            return true;
        }
        crate::discord::env::env_bot_token().is_some()
    }

    pub fn bot_token_source(&self) -> BotTokenSource {
        let config_token = lock(&self.config).bot_token.clone();
        let env_token = crate::discord::env::env_bot_token();
        crate::discord::env::resolve_bot_token(config_token.as_deref(), env_token.as_deref())
            .map(|(_, source)| source)
            .unwrap_or(BotTokenSource::None)
    }

    fn sync_hook_flags(&self, publisher: &Publisher) {
        self.hook_shared.set_context_flags(HookContextFlags {
            hidden_view_open: publisher.channels.hidden_view_open,
            toast_visible: publisher.toast.is_some(),
            toast_expanded: publisher
                .toast
                .as_ref()
                .map(|toast| toast.expanded)
                .unwrap_or(false),
            mini_chat_pinned: publisher.pinned_channel_id.is_some(),
            text_input_active: !matches!(publisher.text_input, TextInputMode::None),
        });
    }

    fn config_snapshot(&self) -> AppConfig {
        lock(&self.config).clone()
    }

    pub fn snapshot(&self) -> OverlaySnapshot {
        let pinned_chat_height_preset = lock(&self.config).pinned_chat_height_preset;
        let publisher = lock(&self.publisher);
        let channels = publisher.channels.clone();
        OverlaySnapshot {
            revision: publisher.revision,
            command_mode: publisher.command_mode.clone(),
            hook_status: publisher.hook_status.clone(),
            accessibility: publisher.accessibility,
            discord: discord_voice_state(&publisher),
            channel_slots: ChannelSlotsState {
                order_mode: publisher.order_mode,
                selected_index: channels.selected_index,
                slots: channels.visible.clone(),
            },
            channels,
            hud_visible: publisher.hud_visible,
            hotkey_mode: publisher.hotkey_mode,
            settings_window_open: publisher.settings_window_open,
            toast: publisher.toast.clone(),
            mini_chat: self.mini_chat_view_locked(&publisher),
            pinned_chat_height_preset,
            presence: publisher.presence.clone(),
            text_input: publisher.text_input.clone(),
            voice_participants: publisher.voice_participants.clone(),
            voice_member_count: publisher.voice_member_count,
            has_bot_token: self.has_bot_token(),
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
            self.sync_hook_flags(publisher);
            return None;
        }
        publisher.channels = view.clone();
        publisher.order_mode = config.channel_order_mode;
        publisher.revision = publisher.revision.wrapping_add(1);
        self.sync_hook_flags(publisher);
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
            self.sync_hook_flags(&publisher);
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
        let (payload, channels_payload, strip_changed) = {
            let mut publisher = lock(&self.publisher);
            let strip_before = voice_strip_visible(&publisher);
            publisher.revision = publisher.revision.wrapping_add(1);
            publisher.discord = DiscordStateInternal {
                connection,
                muted,
                deafened,
                channel,
            };
            let strip_after = voice_strip_visible(&publisher);
            let payload = discord_voice_state(&publisher);
            let channels_payload =
                self.recompute_channels_locked(&mut publisher, &config, None, None);
            (payload, channels_payload, strip_before != strip_after)
        };
        let _ = self
            .app
            .emit(EVENT_DISCORD_VOICE_CHANGED, payload.clone());
        if let Some(channels_payload) = channels_payload {
            self.emit_channels(channels_payload);
        }
        if strip_changed {
            self.reapply_overlay_height();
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
        let result = match self.app_handle() {
            Some(app) => overlay_window::set_overlay_visible(app, visible)
                .map_err(|error| error.to_string()),
            None => Ok(()),
        };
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
        let Some(app) = self.app_handle() else {
            return;
        };
        let config = lock(&self.config).clone();
        let anchor = config.overlay_position;
        let (toast_expanded, mini_chat, voice_strip) = {
            let publisher = lock(&self.publisher);
            let pinned_visible = match config.pinned_chat_display_mode {
                PinnedChatDisplayMode::Always => publisher.pinned_channel_id.is_some(),
                PinnedChatDisplayMode::OnActivity => {
                    if publisher.pinned_channel_id.is_none() {
                        false
                    } else {
                        publisher
                            .pinned_chat_visible_until_ms
                            .map(|until| until > now_ms())
                            .unwrap_or(false)
                    }
                },
            };
            (
                publisher.toast.as_ref().map(|toast| toast.expanded),
                pinned_visible,
                voice_strip_visible(&publisher),
            )
        };
        let height = overlay_window::desired_overlay_height(
            expanded,
            toast_expanded,
            mini_chat,
            voice_strip,
            config.pinned_chat_height_preset,
        );
        if let Err(error) = overlay_window::set_overlay_height(app, height, anchor) {
            eprintln!("[overlay] failed to resize overlay: {error}");
        }
    }

    fn reapply_overlay_height(&self) {
        let expanded = {
            let publisher = lock(&self.publisher);
            publisher.command_mode.active && publisher.command_mode.channels_expanded
        };
        self.apply_overlay_size(expanded);
    }

    pub fn close_sheet_on_action(&self) -> bool {
        lock(&self.config).close_sheet_on_action
    }

    pub fn touch_command_mode_activity(&self) {
        let now = self.runtime.now_ms();
        if let Some(expires_at_ms) = self.runtime.reset_deadline(now) {
            self.publish_activity(expires_at_ms);
        }
    }

    pub fn pinned_chat_channel_id(&self) -> Option<String> {
        lock(&self.config).pinned_chat_channel_id.clone()
    }

    pub fn pinned_chat_webhook_url(&self) -> Option<String> {
        lock(&self.config).pinned_chat_webhook_url.clone()
    }

    pub fn extend_pinned_chat_activity(&self) {
        let config = lock(&self.config).clone();
        if config.pinned_chat_display_mode != PinnedChatDisplayMode::OnActivity {
            return;
        }
        let now = now_ms();
        let until = now.saturating_add(u64::from(config.pinned_chat_auto_hide_sec) * 1000);
        {
            let mut publisher = lock(&self.publisher);
            if publisher.pinned_chat_visible_until_ms == Some(until) {
                return;
            }
            publisher.pinned_chat_visible_until_ms = Some(until);
            self.sync_hook_flags(&publisher);
        }
        self.reapply_overlay_height();
    }

    pub fn tick_pinned_chat_visibility(&self, now: u64) {
        let expired = {
            let mut publisher = lock(&self.publisher);
            let config = lock(&self.config).clone();
            if config.pinned_chat_display_mode != PinnedChatDisplayMode::OnActivity {
                publisher.pinned_chat_visible_until_ms = None;
                false
            } else if publisher
                .pinned_chat_visible_until_ms
                .map(|until| until <= now)
                .unwrap_or(false)
            {
                publisher.pinned_chat_visible_until_ms = None;
                self.sync_hook_flags(&publisher);
                true
            } else {
                false
            }
        };
        if expired {
            self.reapply_overlay_height();
        }
    }

    pub fn current_user_identity(&self) -> (Option<String>, Option<String>) {
        let publisher = lock(&self.publisher);
        match &publisher.current_user {
            Some(user) => (Some(user.name.clone()), user.avatar_url.clone()),
            None => (None, None),
        }
    }

    pub fn channel_is_guild(&self, channel_id: &str) -> bool {
        let publisher = lock(&self.publisher);
        let (_, _, is_dm) = channel_meta_in(&publisher, channel_id);
        !is_dm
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
        let app = self
            .app_handle()
            .ok_or_else(|| "app handle is unavailable".to_string())?;
        crate::settings_window::open(app, self)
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
                if let Err(error) = self.persist_config(&config) {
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

    /// Replaces the voice participant list and emits `discord-voice-changed`
    /// only when the participant set or a speaking/streaming flag changed.
    pub fn set_voice_participants(&self, participants: Vec<VoiceParticipantView>) {
        let changed = {
            let mut publisher = lock(&self.publisher);
            let changed = publisher.voice_participants != participants
                || publisher.voice_member_count != participants.len();
            publisher.voice_member_count = participants.len();
            publisher.voice_participants = participants;
            changed
        };
        if changed {
            self.publish_voice_participants();
        }
    }

    /// Upserts a participant carried by a `VOICE_STATE_CREATE`/`UPDATE` frame.
    /// Speaking is tracked by `SPEAKING_START`/`SPEAKING_STOP`, so an update
    /// (mute/deafen/self_stream change) keeps the existing `speaking` flag and
    /// never touches the other participants.
    pub fn upsert_voice_participant_preserving_speaking(
        &self,
        mut participant: VoiceParticipantView,
    ) {
        let changed = {
            let mut publisher = lock(&self.publisher);
            let is_new = !publisher
                .voice_participants
                .iter()
                .any(|item| item.user_id == participant.user_id);
            if is_new {
                publisher.voice_participants.push(participant);
                publisher.voice_member_count = publisher.voice_participants.len();
                true
            } else {
                let existing = publisher
                    .voice_participants
                    .iter_mut()
                    .find(|item| item.user_id == participant.user_id)
                    .expect("participant exists");
                participant.speaking = existing.speaking;
                if *existing == participant {
                    false
                } else {
                    *existing = participant;
                    true
                }
            }
        };
        if changed {
            self.publish_voice_participants();
        }
    }

    pub fn has_voice_participant(&self, user_id: &str) -> bool {
        lock(&self.publisher)
            .voice_participants
            .iter()
            .any(|item| item.user_id == user_id)
    }

    pub fn remove_voice_participant(&self, user_id: &str) {
        let changed = {
            let mut publisher = lock(&self.publisher);
            let before = publisher.voice_participants.len();
            publisher
                .voice_participants
                .retain(|item| item.user_id != user_id);
            publisher.voice_member_count = publisher.voice_participants.len();
            publisher.voice_participants.len() != before
        };
        if changed {
            self.publish_voice_participants();
        }
    }

    pub fn update_voice_speaking(&self, user_id: &str, speaking: bool) {
        let changed = {
            let mut publisher = lock(&self.publisher);
            let mut changed = false;
            if let Some(participant) = publisher
                .voice_participants
                .iter_mut()
                .find(|item| item.user_id == user_id)
            {
                if participant.speaking != speaking {
                    participant.speaking = speaking;
                    changed = true;
                }
            }
            changed
        };
        if changed {
            self.publish_voice_participants();
        }
    }

    pub fn clear_voice_participants(&self) {
        let changed = {
            let mut publisher = lock(&self.publisher);
            let changed = !publisher.voice_participants.is_empty()
                || publisher.voice_member_count != 0;
            publisher.voice_participants.clear();
            publisher.voice_member_count = 0;
            changed
        };
        if changed {
            self.publish_voice_participants();
        }
    }

    /// Bumps the revision and emits `discord-voice-changed` with the current
    /// participant list. Called only when participants actually changed.
    pub fn publish_voice_participants(&self) -> DiscordVoiceState {
        let payload = {
            let mut publisher = lock(&self.publisher);
            publisher.revision = publisher.revision.wrapping_add(1);
            discord_voice_state(&publisher)
        };
        let _ = self
            .app
            .emit(EVENT_DISCORD_VOICE_CHANGED, payload.clone());
        payload
    }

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
                if let Err(error) = self.persist_config(&config) {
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
            if let Err(error) = self.persist_config(&config) {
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
            if let Err(error) = self.persist_config(&config) {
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
                if let Err(error) = self.persist_config(&config) {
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

    // ---- Phase 5: messages, toast, mini-chat, presence ------------

    fn mini_chat_view_locked(&self, publisher: &Publisher) -> MiniChatView {
        let config = lock(&self.config).clone();
        let Some(channel_id) = publisher.pinned_channel_id.clone() else {
            return MiniChatView {
                channel_id: None,
                channel_name: None,
                guild_name: None,
                is_dm: false,
                messages: Vec::new(),
                unavailable: Some(MiniChatUnavailable::NotPinned),
                send_capability: SendCapability::NotConfigured,
                send_route: None,
                last_send_error: publisher.last_send_error.clone(),
                direct_send_chord: config.keybinds.direct_send_chat.clone(),
            };
        };
        let (channel_name, guild_name, is_dm) = channel_meta_in(publisher, &channel_id);
        let messages = publisher
            .messages
            .last_n(&channel_id, MINI_CHAT_VISIBLE_MESSAGES);
        let connected = matches!(
            publisher.discord.connection,
            DiscordConnectionState::Connected
        );
        let unavailable = if !connected {
            Some(MiniChatUnavailable::NotConnected)
        } else if !publisher.message_stream_available {
            Some(MiniChatUnavailable::StreamUnavailable {
                reason: publisher
                    .stream_unavailable_reason
                    .clone()
                    .unwrap_or_else(|| "missingScope".to_string()),
            })
        } else {
            None
        };
        let capability =
            send_capability_for(publisher, &config, Some(&channel_id), self.has_bot_token());
        MiniChatView {
            channel_id: Some(channel_id),
            channel_name,
            guild_name,
            is_dm,
            messages,
            unavailable,
            send_capability: capability,
            send_route: Some(route_for(&config, is_dm)),
            last_send_error: publisher.last_send_error.clone(),
            direct_send_chord: config.keybinds.direct_send_chat.clone(),
        }
    }

    pub fn mini_chat_view(&self) -> MiniChatView {
        let publisher = lock(&self.publisher);
        self.mini_chat_view_locked(&publisher)
    }

    fn emit_mini_chat_changed(&self) {
        let payload = {
            let mut publisher = lock(&self.publisher);
            publisher.revision = publisher.revision.wrapping_add(1);
            let chat = self.mini_chat_view_locked(&publisher);
            MiniChatChanged {
                revision: publisher.revision,
                chat,
            }
        };
        let _ = self.app.emit(EVENT_MINI_CHAT_CHANGED, payload);
    }

    pub fn set_message_stream_state(
        &self,
        available: bool,
        scopes: Vec<String>,
        reason: Option<String>,
    ) {
        let changed = {
            let mut publisher = lock(&self.publisher);
            let changed = publisher.message_stream_available != available
                || publisher.granted_scopes != scopes
                || publisher.stream_unavailable_reason != reason;
            publisher.message_stream_available = available;
            publisher.granted_scopes = scopes;
            publisher.stream_unavailable_reason = reason;
            changed
        };
        if changed {
            self.emit_mini_chat_changed();
            self.publish_settings_changed();
        }
    }

    pub fn set_current_user(&self, id: String, name: String, avatar_url: Option<String>) {
        let mut publisher = lock(&self.publisher);
        publisher.current_user = Some(CurrentUser {
            id,
            name,
            avatar_url,
        });
    }

    pub fn should_ingest_message(&self, message: &ChatMessage) -> bool {
        let config = self.config_snapshot();
        if config.pinned_chat_channel_id.as_deref() == Some(message.channel_id.as_str()) {
            return true;
        }
        if !message.is_own {
            let publisher = lock(&self.publisher);
            if publisher
                .discord
                .channel
                .as_ref()
                .map(|channel| channel.id.as_str())
                == Some(message.channel_id.as_str())
            {
                return true;
            }
            if message.is_dm && config.notify_dms {
                return true;
            }
        }
        false
    }

    pub fn ingest_message(&self, message: ChatMessage) {
        let config = self.config_snapshot();
        let now = now_ms();
        let mut toast_payload: Option<MessageToastChanged> = None;
        let mut mini_payload: Option<MiniChatChanged> = None;
        let mut toast_changed = false;
        {
            let mut publisher = lock(&self.publisher);
            if !publisher.dedupe.insert(message.id.clone()) {
                return;
            }
            publisher.dedupe_order.push_back(message.id.clone());
            while publisher.dedupe_order.len() > DEDUPE_CAP {
                if let Some(old) = publisher.dedupe_order.pop_front() {
                    publisher.dedupe.remove(&old);
                }
            }
            publisher
                .known_channel_guilds
                .insert(message.channel_id.clone(), message.guild_id.clone());
            let store_changed = publisher.messages.push_message(message.clone());
            let is_pinned =
                publisher.pinned_channel_id.as_deref() == Some(message.channel_id.as_str());
            if is_pinned {
                drop(publisher);
                self.extend_pinned_chat_activity();
                publisher = lock(&self.publisher);
            }
            if is_pinned && store_changed {
                publisher.revision = publisher.revision.wrapping_add(1);
                let chat = self.mini_chat_view_locked(&publisher);
                mini_payload = Some(MiniChatChanged {
                    revision: publisher.revision,
                    chat,
                });
            }

            let selected_voice = publisher
                .discord
                .channel
                .as_ref()
                .map(|channel| channel.id.clone());
            let pinned_chat_visible = match config.pinned_chat_display_mode {
                PinnedChatDisplayMode::Always => is_pinned,
                PinnedChatDisplayMode::OnActivity => {
                    is_pinned
                        && publisher
                            .pinned_chat_visible_until_ms
                            .map(|until| until > now)
                            .unwrap_or(false)
                }
            };
            let should_notify = config.notifications_enabled
                && !message.is_own
                && (is_pinned
                    || selected_voice.as_deref() == Some(message.channel_id.as_str())
                    || (message.is_dm && config.notify_dms))
                && !(is_pinned && pinned_chat_visible)
                && !publisher.presence.notifications_suppressed
                && matches!(publisher.text_input, TextInputMode::None)
                && !publisher.settings_window_open;
            if should_notify {
                let expanded = publisher
                    .toast
                    .as_ref()
                    .map(|toast| toast.expanded)
                    .unwrap_or(false);
                if expanded {
                    if publisher.toast_pending.len() >= TOAST_PENDING_CAP {
                        publisher.toast_pending.pop_front();
                    }
                    publisher.toast_pending.push_back(message);
                } else {
                    let toast = build_toast(&publisher, &message, now, &config);
                    publisher.toast = Some(toast);
                    publisher.revision = publisher.revision.wrapping_add(1);
                    let toast_clone = publisher.toast.clone();
                    toast_payload = Some(MessageToastChanged {
                        revision: publisher.revision,
                        toast: toast_clone,
                    });
                    self.sync_hook_flags(&publisher);
                    toast_changed = true;
                }
            }
        }
        if let Some(payload) = mini_payload {
            let _ = self.app.emit(EVENT_MINI_CHAT_CHANGED, payload);
        }
        if let Some(payload) = toast_payload {
            let _ = self.app.emit(EVENT_MESSAGE_TOAST_CHANGED, payload);
        }
        if toast_changed {
            self.reapply_overlay_height();
        }
    }

    pub fn apply_message_update(&self, message: ChatMessage) {
        let config = self.config_snapshot();
        let mut mini_payload = None;
        let mut toast_payload = None;
        {
            let mut publisher = lock(&self.publisher);
            if !publisher.messages.apply_update(message.clone()) {
                return;
            }
            let is_pinned =
                publisher.pinned_channel_id.as_deref() == Some(message.channel_id.as_str());
            if is_pinned {
                publisher.revision = publisher.revision.wrapping_add(1);
                let chat = self.mini_chat_view_locked(&publisher);
                mini_payload = Some(MiniChatChanged {
                    revision: publisher.revision,
                    chat,
                });
            }
            let toast_matches = publisher
                .toast
                .as_ref()
                .map(|toast| toast.message.id == message.id)
                .unwrap_or(false);
            if toast_matches {
                if let Some(toast) = publisher.toast.as_mut() {
                    let single_line = messages::single_line(&message.content);
                    toast.message = message;
                    toast.message.single_line = single_line;
                }
                publisher.revision = publisher.revision.wrapping_add(1);
                let toast_clone = publisher.toast.clone();
                toast_payload = Some(MessageToastChanged {
                    revision: publisher.revision,
                    toast: toast_clone,
                });
            }
            let _ = &config;
        }
        if let Some(payload) = mini_payload {
            let _ = self.app.emit(EVENT_MINI_CHAT_CHANGED, payload);
        }
        if let Some(payload) = toast_payload {
            let _ = self.app.emit(EVENT_MESSAGE_TOAST_CHANGED, payload);
        }
    }

    pub fn apply_message_delete(&self, channel_id: Option<&str>, message_id: &str) {
        let config = self.config_snapshot();
        let now = now_ms();
        let mut mini_payload = None;
        let mut toast_payload = None;
        let mut toast_changed = false;
        {
            let mut publisher = lock(&self.publisher);
            let store_changed = publisher.messages.apply_delete(channel_id, message_id);
            let toast_matches = publisher
                .toast
                .as_ref()
                .map(|toast| toast.message.id == message_id)
                .unwrap_or(false);
            if !store_changed && !toast_matches {
                return;
            }
            let pinned_affected = publisher
                .pinned_channel_id
                .as_deref()
                .map(|pinned| channel_id.is_none() || channel_id == Some(pinned))
                .unwrap_or(false);
            if store_changed && pinned_affected {
                publisher.revision = publisher.revision.wrapping_add(1);
                let chat = self.mini_chat_view_locked(&publisher);
                mini_payload = Some(MiniChatChanged {
                    revision: publisher.revision,
                    chat,
                });
            }
            if toast_matches {
                promote_next_pending(&mut publisher, &config, now);
                publisher.revision = publisher.revision.wrapping_add(1);
                let toast_clone = publisher.toast.clone();
                toast_payload = Some(MessageToastChanged {
                    revision: publisher.revision,
                    toast: toast_clone,
                });
                self.sync_hook_flags(&publisher);
                toast_changed = true;
            }
        }
        if let Some(payload) = mini_payload {
            let _ = self.app.emit(EVENT_MINI_CHAT_CHANGED, payload);
        }
        if let Some(payload) = toast_payload {
            let _ = self.app.emit(EVENT_MESSAGE_TOAST_CHANGED, payload);
        }
        if toast_changed {
            self.reapply_overlay_height();
        }
    }

    pub fn dismiss_toast(&self, message_id: Option<String>) {
        let config = self.config_snapshot();
        let now = now_ms();
        let payload = {
            let mut publisher = lock(&self.publisher);
            let Some(toast) = publisher.toast.as_ref() else {
                return;
            };
            if let Some(id) = message_id.as_deref() {
                if toast.message.id != id {
                    return;
                }
            }
            promote_next_pending(&mut publisher, &config, now);
            publisher.revision = publisher.revision.wrapping_add(1);
            let toast_clone = publisher.toast.clone();
            self.sync_hook_flags(&publisher);
            MessageToastChanged {
                revision: publisher.revision,
                toast: toast_clone,
            }
        };
        let _ = self.app.emit(EVENT_MESSAGE_TOAST_CHANGED, payload);
        self.reapply_overlay_height();
    }

    fn tick_toast(&self, now: u64) {
        let config = self.config_snapshot();
        let payload = {
            let mut publisher = lock(&self.publisher);
            let expired = publisher
                .toast
                .as_ref()
                .and_then(|toast| toast.expires_at_ms)
                .map(|expires_at_ms| expires_at_ms <= now)
                .unwrap_or(false);
            if !expired {
                return;
            }
            promote_next_pending(&mut publisher, &config, now);
            publisher.revision = publisher.revision.wrapping_add(1);
            let toast_clone = publisher.toast.clone();
            self.sync_hook_flags(&publisher);
            MessageToastChanged {
                revision: publisher.revision,
                toast: toast_clone,
            }
        };
        let _ = self.app.emit(EVENT_MESSAGE_TOAST_CHANGED, payload);
        self.reapply_overlay_height();
    }

    pub fn expand_toast_for_reply(&self) {
        let mode = {
            let mut publisher = lock(&self.publisher);
            let Some(toast) = publisher.toast.as_ref() else {
                return;
            };
            let channel_id = toast.message.channel_id.clone();
            let message_id = toast.message.id.clone();
            let reply_allowed = toast.reply_allowed;
            if let Some(toast) = publisher.toast.as_mut() {
                toast.expanded = true;
                toast.expires_at_ms = None;
            }
            publisher.revision = publisher.revision.wrapping_add(1);
            let toast_clone = publisher.toast.clone();
            let payload = MessageToastChanged {
                revision: publisher.revision,
                toast: toast_clone,
            };
            let _ = self.app.emit(EVENT_MESSAGE_TOAST_CHANGED, payload);
            self.sync_hook_flags(&publisher);
            if reply_allowed {
                Some(TextInputMode::ToastReply {
                    channel_id,
                    message_id,
                })
            } else {
                None
            }
        };
        self.reapply_overlay_height();
        if let Some(mode) = mode {
            self.begin_text_input(mode);
        }
    }

    pub fn publish_presence_status(&self, status: PresenceStatus, source: PresenceSource) {
        let config = self.config_snapshot();
        let suppressed = matches!(status, PresenceStatus::Dnd | PresenceStatus::Invisible)
            || config.presence_override == PresenceOverride::Quiet;
        let effective_source = if config.presence_override == PresenceOverride::Quiet {
            PresenceSource::Manual
        } else {
            source
        };
        let new_state = PresenceState {
            status,
            source: effective_source,
            notifications_suppressed: suppressed,
            updated_at_ms: now_ms(),
        };
        let mut toast_payload = None;
        let mut toast_changed = false;
        let presence_payload = {
            let mut publisher = lock(&self.publisher);
            if publisher.presence == new_state {
                return;
            }
            publisher.presence = new_state.clone();
            publisher.revision = publisher.revision.wrapping_add(1);
            let payload = PresenceChanged {
                revision: publisher.revision,
                presence: new_state,
            };
            if suppressed {
                let collapsed_toast = publisher
                    .toast
                    .as_ref()
                    .map(|toast| !toast.expanded)
                    .unwrap_or(false);
                if collapsed_toast {
                    publisher.toast = None;
                    publisher.revision = publisher.revision.wrapping_add(1);
                    toast_payload = Some(MessageToastChanged {
                        revision: publisher.revision,
                        toast: None,
                    });
                    toast_changed = true;
                }
            }
            self.sync_hook_flags(&publisher);
            payload
        };
        let _ = self.app.emit(EVENT_PRESENCE_CHANGED, presence_payload);
        if let Some(payload) = toast_payload {
            let _ = self.app.emit(EVENT_MESSAGE_TOAST_CHANGED, payload);
        }
        if toast_changed {
            self.reapply_overlay_height();
        }
    }

    fn refresh_presence_after_settings(&self, config: &AppConfig) {
        let mut presence_payload = None;
        let mut toast_payload = None;
        let mut toast_changed = false;
        {
            let mut publisher = lock(&self.publisher);
            let current = publisher.presence.clone();
            let source = if config.presence_override == PresenceOverride::Quiet {
                PresenceSource::Manual
            } else if current.source == PresenceSource::Manual {
                PresenceSource::Unknown
            } else {
                current.source
            };
            let suppressed = matches!(
                current.status,
                PresenceStatus::Dnd | PresenceStatus::Invisible
            ) || config.presence_override == PresenceOverride::Quiet;
            let next = PresenceState {
                status: current.status,
                source,
                notifications_suppressed: suppressed,
                updated_at_ms: current.updated_at_ms,
            };
            if next != current {
                publisher.presence = next.clone();
                publisher.revision = publisher.revision.wrapping_add(1);
                presence_payload = Some(PresenceChanged {
                    revision: publisher.revision,
                    presence: next,
                });
            }
            if suppressed {
                let collapsed = publisher
                    .toast
                    .as_ref()
                    .map(|toast| !toast.expanded)
                    .unwrap_or(false);
                if collapsed {
                    publisher.toast = None;
                    publisher.revision = publisher.revision.wrapping_add(1);
                    toast_payload = Some(MessageToastChanged {
                        revision: publisher.revision,
                        toast: None,
                    });
                    toast_changed = true;
                }
            }
            self.sync_hook_flags(&publisher);
        }
        if let Some(payload) = presence_payload {
            let _ = self.app.emit(EVENT_PRESENCE_CHANGED, payload);
        }
        if let Some(payload) = toast_payload {
            let _ = self.app.emit(EVENT_MESSAGE_TOAST_CHANGED, payload);
        }
        if toast_changed {
            self.reapply_overlay_height();
        }
    }

    fn record_local_send_failure(&self, channel_id: Option<String>, error: MessageSendError) {
        let config = self.config_snapshot();
        let channel_id = channel_id.or(config.pinned_chat_channel_id.clone());
        let mut mini_payload = None;
        let payload = {
            let mut publisher = lock(&self.publisher);
            publisher.last_send_error = Some(error.clone());
            publisher.revision = publisher.revision.wrapping_add(1);
            let result = MessageSendResultPayload {
                revision: publisher.revision,
                channel_id: channel_id.clone().unwrap_or_default(),
                nonce: String::new(),
                ok: false,
                message: None,
                error: Some(error),
            };
            let affects_pinned = match channel_id.as_deref() {
                Some(id) => publisher.pinned_channel_id.as_deref() == Some(id),
                None => true,
            };
            if affects_pinned {
                publisher.revision = publisher.revision.wrapping_add(1);
                let chat = self.mini_chat_view_locked(&publisher);
                mini_payload = Some(MiniChatChanged {
                    revision: publisher.revision,
                    chat,
                });
            }
            result
        };
        let _ = self.app.emit(EVENT_MESSAGE_SEND_RESULT, payload);
        if let Some(payload) = mini_payload {
            let _ = self.app.emit(EVENT_MINI_CHAT_CHANGED, payload);
        }
    }

    pub fn send_chat_message(
        &self,
        channel_id: Option<String>,
        content: String,
        reply_to: Option<String>,
    ) -> Result<(), String> {
        let config = self.config_snapshot();
        let target = channel_id
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
            .or_else(|| config.pinned_chat_channel_id.clone());
        let Some(channel_id) = target else {
            let error = MessageSendError {
                code: MessageSendErrorCode::NotConfigured,
                message: "No channel is pinned for sending".to_string(),
                http_status: None,
                retry_after_ms: None,
            };
            self.record_local_send_failure(None, error.clone());
            return Err(error.message);
        };
        let content = match validate_content(&content) {
            Ok(content) => content,
            Err(error) => {
                self.record_local_send_failure(Some(channel_id), error.clone());
                return Err(error.message);
            }
        };
        {
            let publisher = lock(&self.publisher);
            let (_, _, is_dm) = channel_meta_in(&publisher, &channel_id);
            if route_for(&config, is_dm) == SendRoute::Rest && !self.has_bot_token() {
                drop(publisher);
                let error = MessageSendError {
                    code: MessageSendErrorCode::NotConfigured,
                    message: BOT_TOKEN_MISSING_MESSAGE.to_string(),
                    http_status: None,
                    retry_after_ms: None,
                };
                self.record_local_send_failure(Some(channel_id), error.clone());
                return Err(error.message);
            }
            if !matches!(publisher.discord.connection, DiscordConnectionState::Connected) {
                drop(publisher);
                let error = MessageSendError {
                    code: MessageSendErrorCode::Offline,
                    message: "Discord is not connected".to_string(),
                    http_status: None,
                    retry_after_ms: None,
                };
                self.record_local_send_failure(Some(channel_id), error.clone());
                return Err(error.message);
            }
        }

        let nonce = format!(
            "{}-{}",
            now_ms(),
            self.send_nonce.fetch_add(1, Ordering::Relaxed)
        );
        let timestamp_ms = now_ms();
        let mut mini_payload = None;
        let request = {
            let mut publisher = lock(&self.publisher);
            let (_, _, is_dm) = channel_meta_in(&publisher, &channel_id);
            let guild_id = publisher
                .known_channel_guilds
                .get(&channel_id)
                .cloned()
                .flatten();
            let (author_id, author_name, avatar_url) = publisher
                .current_user
                .as_ref()
                .map(|user| {
                    (
                        user.id.clone(),
                        user.name.clone(),
                        user.avatar_url.clone(),
                    )
                })
                .unwrap_or_else(|| (String::new(), "You".to_string(), None));
            let pending_message = ChatMessage {
                id: format!("pending:{nonce}"),
                channel_id: channel_id.clone(),
                guild_id,
                author_id,
                author_name,
                author_avatar_url: avatar_url,
                timestamp_ms,
                content: content.clone(),
                single_line: messages::single_line(&content),
                media: Vec::new(),
                badges: MessageBadges::default(),
                mentions_me: false,
                is_dm,
                is_own: true,
                pending: true,
                failed: false,
            };
            let _ = publisher.messages.push_message(pending_message);
            publisher.last_send_error = None;
            let mention_reply_author = reply_to
                .as_deref()
                .and_then(|message_id| publisher.messages.find_author(&channel_id, message_id));
            if publisher.pinned_channel_id.as_deref() == Some(channel_id.as_str()) {
                publisher.revision = publisher.revision.wrapping_add(1);
                let chat = self.mini_chat_view_locked(&publisher);
                mini_payload = Some(MiniChatChanged {
                    revision: publisher.revision,
                    chat,
                });
            }
            SendMessageRequest {
                channel_id: channel_id.clone(),
                content,
                nonce,
                reply_to,
                mention_reply_author,
            }
        };
        if let Some(payload) = mini_payload {
            let _ = self.app.emit(EVENT_MINI_CHAT_CHANGED, payload);
        }
        self.discord.send_message(request);
        Ok(())
    }

    pub fn apply_send_success(&self, request: &SendMessageRequest, sent: SentMessage) {
        let mut mini_payload = None;
        let payload = {
            let mut publisher = lock(&self.publisher);
            let pending = publisher
                .messages
                .find_by_nonce(&request.channel_id, &request.nonce);
            let mut acked = match pending {
                Some(message) => message,
                None => {
                    let (author_id, author_name, avatar_url) = publisher
                        .current_user
                        .as_ref()
                        .map(|user| {
                            (
                                user.id.clone(),
                                user.name.clone(),
                                user.avatar_url.clone(),
                            )
                        })
                        .unwrap_or_else(|| (String::new(), "You".to_string(), None));
                    let (_, _, is_dm) = channel_meta_in(&publisher, &request.channel_id);
                    let guild_id = publisher
                        .known_channel_guilds
                        .get(&request.channel_id)
                        .cloned()
                        .flatten();
                    ChatMessage {
                        id: String::new(),
                        channel_id: request.channel_id.clone(),
                        guild_id,
                        author_id,
                        author_name,
                        author_avatar_url: avatar_url,
                        timestamp_ms: sent.timestamp_ms,
                        content: request.content.clone(),
                        single_line: messages::single_line(&request.content),
                        media: Vec::new(),
                        badges: MessageBadges::default(),
                        mentions_me: false,
                        is_dm,
                        is_own: true,
                        pending: false,
                        failed: false,
                    }
                }
            };
            acked.id = sent.id;
            acked.channel_id = sent.channel_id;
            acked.timestamp_ms = sent.timestamp_ms;
            acked.pending = false;
            acked.failed = false;
            acked.is_own = true;
            let _ = publisher.messages.upsert_by_nonce(
                &request.channel_id,
                &request.nonce,
                acked.clone(),
            );
            publisher.last_send_error = None;
            publisher.revision = publisher.revision.wrapping_add(1);
            let result = MessageSendResultPayload {
                revision: publisher.revision,
                channel_id: request.channel_id.clone(),
                nonce: request.nonce.clone(),
                ok: true,
                message: Some(acked),
                error: None,
            };
            if publisher.pinned_channel_id.as_deref() == Some(request.channel_id.as_str()) {
                publisher.revision = publisher.revision.wrapping_add(1);
                let chat = self.mini_chat_view_locked(&publisher);
                mini_payload = Some(MiniChatChanged {
                    revision: publisher.revision,
                    chat,
                });
            }
            result
        };
        let _ = self.app.emit(EVENT_MESSAGE_SEND_RESULT, payload);
        if let Some(payload) = mini_payload {
            let _ = self.app.emit(EVENT_MINI_CHAT_CHANGED, payload);
        }
    }

    pub fn apply_send_failure(
        &self,
        channel_id: &str,
        nonce: &str,
        error: MessageSendError,
    ) {
        let mut mini_payload = None;
        let payload = {
            let mut publisher = lock(&self.publisher);
            let _ = publisher.messages.mark_failed_by_nonce(channel_id, nonce);
            publisher.last_send_error = Some(error.clone());
            publisher.revision = publisher.revision.wrapping_add(1);
            let result = MessageSendResultPayload {
                revision: publisher.revision,
                channel_id: channel_id.to_string(),
                nonce: nonce.to_string(),
                ok: false,
                message: None,
                error: Some(error),
            };
            if publisher.pinned_channel_id.as_deref() == Some(channel_id) {
                publisher.revision = publisher.revision.wrapping_add(1);
                let chat = self.mini_chat_view_locked(&publisher);
                mini_payload = Some(MiniChatChanged {
                    revision: publisher.revision,
                    chat,
                });
            }
            result
        };
        let _ = self.app.emit(EVENT_MESSAGE_SEND_RESULT, payload);
        if let Some(payload) = mini_payload {
            let _ = self.app.emit(EVENT_MINI_CHAT_CHANGED, payload);
        }
    }

    pub fn set_pinned_chat_channel(
        &self,
        channel_id: Option<String>,
    ) -> Result<SettingsState, String> {
        let normalized = channel_id
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty());
        let previous = {
            let mut config = lock(&self.config);
            let previous = config.pinned_chat_channel_id.clone();
            config.pinned_chat_channel_id = normalized.clone();
            self.persist_config(&config)?;
            previous
        };
        if previous != normalized {
            if let Some(old) = previous {
                self.discord.unsubscribe_channel(old);
            }
            if let Some(new) = normalized.clone() {
                self.discord.subscribe_channel(new);
            }
        }
        let payload = {
            let mut publisher = lock(&self.publisher);
            publisher.pinned_channel_id = normalized;
            publisher.last_send_error = None;
            publisher.revision = publisher.revision.wrapping_add(1);
            let chat = self.mini_chat_view_locked(&publisher);
            self.sync_hook_flags(&publisher);
            MiniChatChanged {
                revision: publisher.revision,
                chat,
            }
        };
        let _ = self.app.emit(EVENT_MINI_CHAT_CHANGED, payload);
        self.reapply_overlay_height();
        Ok(self.publish_settings_changed())
    }

    // ---- Phase 5: Text Input Mode --------------------------------

    pub fn begin_text_input(&self, mode: TextInputMode) {
        if matches!(mode, TextInputMode::MiniChatReply { .. }) {
            self.extend_pinned_chat_activity();
        }
        if matches!(mode, TextInputMode::None) {
            return;
        }
        if self.runtime.is_active() {
            self.exit_command_mode(CommandModeExitReason::Suspended);
        }
        self.hook_shared.set_suspended(true);
        let now = now_ms();
        let window_focused = match self.app_handle() {
            Some(app) => match overlay_window::set_overlay_interactive_input(app, true) {
                Ok(focused) => focused,
                Err(error) => {
                    eprintln!("[text-input] failed to grant OS focus: {error}");
                    false
                }
            },
            None => false,
        };
        let inactivity_deadline = now.saturating_add(TEXT_INPUT_INACTIVITY_TIMEOUT_MS);
        let hard_deadline = now.saturating_add(TEXT_INPUT_HARD_MAX_MS);
        let expires_at_ms = inactivity_deadline.min(hard_deadline);
        let payload = {
            let mut publisher = lock(&self.publisher);
            publisher.text_input = mode.clone();
            publisher.text_input_inactivity_deadline_ms = Some(inactivity_deadline);
            publisher.text_input_hard_deadline_ms = Some(hard_deadline);
            publisher.text_input_window_focused = window_focused;
            publisher.revision = publisher.revision.wrapping_add(1);
            self.sync_hook_flags(&publisher);
            TextInputChanged {
                revision: publisher.revision,
                mode,
                expires_at_ms: Some(expires_at_ms),
                window_focused,
            }
        };
        let _ = self.app.emit(EVENT_TEXT_INPUT_CHANGED, payload);
        self.reapply_overlay_height();
    }

    pub fn end_text_input(&self, cancel: bool) {
        let previous = {
            let publisher = lock(&self.publisher);
            publisher.text_input.clone()
        };
        if matches!(previous, TextInputMode::None) {
            return;
        }
        if let Some(app) = self.app_handle() {
            if let Err(error) = overlay_window::set_overlay_interactive_input(app, false) {
                eprintln!("[text-input] failed to restore overlay input state: {error}");
            }
        }
        let payload = {
            let mut publisher = lock(&self.publisher);
            publisher.text_input = TextInputMode::None;
            publisher.text_input_inactivity_deadline_ms = None;
            publisher.text_input_hard_deadline_ms = None;
            publisher.text_input_window_focused = false;
            publisher.revision = publisher.revision.wrapping_add(1);
            self.sync_hook_flags(&publisher);
            TextInputChanged {
                revision: publisher.revision,
                mode: TextInputMode::None,
                expires_at_ms: None,
                window_focused: false,
            }
        };
        let _ = self.app.emit(EVENT_TEXT_INPUT_CHANGED, payload);
        self.hook_shared.set_suspended(false);

        if let TextInputMode::ToastReply { message_id, .. } = previous {
            if cancel {
                let toast_payload = {
                    let mut publisher = lock(&self.publisher);
                    let matches_toast = publisher
                        .toast
                        .as_ref()
                        .map(|toast| toast.message.id == message_id)
                        .unwrap_or(false);
                    if !matches_toast {
                        None
                    } else {
                        if let Some(toast) = publisher.toast.as_mut() {
                            toast.expanded = false;
                            toast.expires_at_ms = Some(now_ms().saturating_add(5_000));
                        }
                        publisher.revision = publisher.revision.wrapping_add(1);
                        let toast_clone = publisher.toast.clone();
                        self.sync_hook_flags(&publisher);
                        Some(MessageToastChanged {
                            revision: publisher.revision,
                            toast: toast_clone,
                        })
                    }
                };
                if let Some(payload) = toast_payload {
                    let _ = self.app.emit(EVENT_MESSAGE_TOAST_CHANGED, payload);
                }
            } else {
                self.dismiss_toast(Some(message_id));
            }
        }
        self.reapply_overlay_height();
    }

    pub fn note_text_input_activity(&self) {
        let payload = {
            let mut publisher = lock(&self.publisher);
            if matches!(publisher.text_input, TextInputMode::None) {
                return;
            }
            let now = now_ms();
            let hard_deadline = publisher
                .text_input_hard_deadline_ms
                .unwrap_or_else(|| now.saturating_add(TEXT_INPUT_HARD_MAX_MS));
            let next = now
                .saturating_add(TEXT_INPUT_INACTIVITY_TIMEOUT_MS)
                .min(hard_deadline);
            publisher.text_input_inactivity_deadline_ms = Some(next);
            publisher.revision = publisher.revision.wrapping_add(1);
            TextInputChanged {
                revision: publisher.revision,
                mode: publisher.text_input.clone(),
                expires_at_ms: Some(next),
                window_focused: publisher.text_input_window_focused,
            }
        };
        let _ = self.app.emit(EVENT_TEXT_INPUT_CHANGED, payload);
    }

    fn tick_text_input(&self, now: u64) {
        let due = {
            let publisher = lock(&self.publisher);
            if matches!(publisher.text_input, TextInputMode::None) {
                false
            } else {
                let inactivity = publisher
                    .text_input_inactivity_deadline_ms
                    .unwrap_or(u64::MAX);
                let hard = publisher.text_input_hard_deadline_ms.unwrap_or(u64::MAX);
                now >= inactivity || now >= hard
            }
        };
        if due {
            self.end_text_input(true);
        }
    }

    pub fn tick_timers(&self) {
        let now = now_ms();
        self.tick_toast(now);
        self.tick_text_input(now);
        self.tick_pinned_chat_visibility(now);
    }

    pub fn request_reauth(&self) {
        self.discord.request_reauth();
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
        let has_bot_token = self.has_bot_token();
        let bot_token_source = self.bot_token_source();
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
            close_sheet_on_action: config.close_sheet_on_action,
            notifications_enabled: config.notifications_enabled,
            notify_dms: config.notify_dms,
            toast_timeout_ms: config.toast_timeout_ms,
            presence_override: config.presence_override,
            pinned_chat_channel_id: config.pinned_chat_channel_id.clone(),
            pinned_chat_channel_name: config.pinned_chat_channel_id.as_deref().and_then(|id| {
                let (name, _, _) = channel_meta_in(publisher, id);
                if let Some(name) = name {
                    if !name.is_empty() {
                        return Some(format!("#{name}"));
                    }
                }
                config.guilds.values().find_map(|guild| {
                    guild.channel_names.get(id).map(|name| format!("#{name}"))
                })
            }),
            pinned_chat_display_mode: config.pinned_chat_display_mode,
            pinned_chat_auto_hide_sec: config.pinned_chat_auto_hide_sec,
            pinned_chat_height_preset: config.pinned_chat_height_preset,
            message_stream_available: publisher.message_stream_available,
            send_capability: send_capability_for(
                publisher,
                config,
                config.pinned_chat_channel_id.as_deref(),
                has_bot_token,
            ),
            has_bot_token,
            bot_token_source,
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
            if let Some(close) = patch.close_sheet_on_action {
                candidate.close_sheet_on_action = close;
            }
            if let Some(enabled) = patch.notifications_enabled {
                candidate.notifications_enabled = enabled;
            }
            if let Some(notify_dms) = patch.notify_dms {
                candidate.notify_dms = notify_dms;
            }
            if let Some(timeout_ms) = patch.toast_timeout_ms {
                candidate.toast_timeout_ms = timeout_ms;
            }
            if let Some(override_mode) = patch.presence_override {
                candidate.presence_override = override_mode;
            }
            if let Some(display_mode) = patch.pinned_chat_display_mode {
                candidate.pinned_chat_display_mode = display_mode;
            }
            if let Some(auto_hide_sec) = patch.pinned_chat_auto_hide_sec {
                candidate.pinned_chat_auto_hide_sec = auto_hide_sec;
            }
            if let Some(preset) = patch.pinned_chat_height_preset {
                candidate.pinned_chat_height_preset = preset;
            }
            if let Some(webhook) = patch.pinned_chat_webhook_url.as_deref() {
                let trimmed = webhook.trim();
                if trimmed.is_empty() {
                    candidate.pinned_chat_webhook_url = None;
                } else if valid_webhook_url(trimmed) {
                    candidate.pinned_chat_webhook_url = Some(trimmed.to_string());
                } else {
                    return Err(
                        "Webhook URL must start with https://discord.com/api/webhooks/".to_string(),
                    );
                }
            }
            if let Some(token) = patch.bot_token.as_deref() {
                let trimmed = token.trim();
                candidate.bot_token = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                };
            }
            candidate.normalize();
            candidate
        };

        // Validation happens before anything is persisted or swapped.
        let compiled = Keymap::compile(candidate.hotkey_mode, &candidate.keybinds)?;

        let (hotkey_mode, height_preset_changed) = {
            let mut config = lock(&self.config);
            let height_preset_changed =
                config.pinned_chat_height_preset != candidate.pinned_chat_height_preset;
            self.persist_config(&candidate)?;
            *config = candidate.clone();
            config.normalize();
            (config.hotkey_mode, height_preset_changed)
        };

        self.hook_shared.set_keymap(compiled);
        {
            let mut publisher = lock(&self.publisher);
            publisher.hotkey_mode = hotkey_mode;
        }
        if height_preset_changed {
            self.reapply_overlay_height();
        }
        self.refresh_presence_after_settings(&candidate);
        self.emit_mini_chat_changed();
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
            self.persist_config(&config)?;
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
            self.persist_config(&config)?;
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
            self.persist_config(&config)?;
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
        let app = self
            .app_handle()
            .ok_or_else(|| "app handle is unavailable".to_string())?;
        let position =
            overlay_window::move_overlay(app, dx, dy).map_err(|error| error.to_string())?;
        let mut config = lock(&self.config);
        config.overlay_position = Some(position);
        if let Err(error) = self.persist_config(&config) {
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

    /// Drains events recorded while the app handle is absent (tests only).
    #[cfg(test)]
    pub(crate) fn take_recorded_events(&self) -> Vec<(String, serde_json::Value)> {
        self.app.take_recorded()
    }
}

/// Builds an `AppState` backed by a recording event sink for unit tests.
#[cfg(test)]
pub(crate) fn test_app_state(mut config: AppConfig) -> Arc<AppState> {
    config.normalize();
    let (hook_tx, _hook_rx) = mpsc::channel();
    let (discord_tx, _discord_rx) = mpsc::channel();
    AppState::with_parts(
        EventSink::test(),
        config,
        Arc::new(CommandModeRuntime::new(crate::contract::COMMAND_MODE_TIMEOUT_MS)),
        hook_tx,
        DiscordHandle::new(discord_tx),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{KeyChord, KeybindModifier, COMMAND_MODE_TIMEOUT_MS};

    fn participant(user_id: &str, display_name: &str, speaking: bool) -> VoiceParticipantView {
        VoiceParticipantView {
            user_id: user_id.to_string(),
            display_name: display_name.to_string(),
            avatar_url: None,
            speaking,
            streaming: false,
        }
    }

    fn test_state(config: AppConfig) -> Arc<AppState> {
        let _ = COMMAND_MODE_TIMEOUT_MS;
        test_app_state(config)
    }

    fn event_count(state: &AppState, event: &str) -> usize {
        state
            .app
            .take_recorded()
            .iter()
            .filter(|(name, _)| name == event)
            .count()
    }

    #[test]
    fn save_settings_bot_token_absent_keeps_existing_and_empty_clears() {
        let mut config = AppConfig::default();
        config.bot_token = Some("existing-token".to_string());
        let state = test_state(config);

        state.save_settings(SettingsPatch::default()).unwrap();
        assert_eq!(
            lock(&state.config).bot_token.as_deref(),
            Some("existing-token")
        );

        state
            .save_settings(SettingsPatch {
                bot_token: Some("  Bot new-token  ".to_string()),
                ..SettingsPatch::default()
            })
            .unwrap();
        assert_eq!(lock(&state.config).bot_token.as_deref(), Some("new-token"));

        state
            .save_settings(SettingsPatch {
                bot_token: Some(String::new()),
                ..SettingsPatch::default()
            })
            .unwrap();
        assert!(lock(&state.config).bot_token.is_none());
    }

    #[test]
    fn send_capability_not_configured_without_bot_token_or_webhook() {
        let state = test_state(AppConfig::default());
        {
            let mut publisher = lock(&state.publisher);
            publisher.discord.connection = DiscordConnectionState::Connected;
            publisher
                .known_channel_guilds
                .insert("111".to_string(), Some("900".to_string()));
            let config = state.config_snapshot();
            assert_eq!(
                send_capability_for(&publisher, &config, Some("111"), false),
                SendCapability::NotConfigured
            );
            assert_eq!(
                send_capability_for(&publisher, &config, None, true),
                SendCapability::NotConfigured
            );
            assert_eq!(
                send_capability_for(&publisher, &config, Some("111"), true),
                SendCapability::Ready
            );
            publisher.last_send_error = Some(MessageSendError {
                code: MessageSendErrorCode::Unauthorized,
                message: "bad token".to_string(),
                http_status: Some(401),
                retry_after_ms: None,
            });
            assert_eq!(
                send_capability_for(&publisher, &config, Some("111"), true),
                SendCapability::MissingScope
            );
            publisher.discord.connection = DiscordConnectionState::Disconnected {
                message: "offline".to_string(),
            };
            assert_eq!(
                send_capability_for(&publisher, &config, Some("111"), true),
                SendCapability::DiscordDisconnected
            );
        }

        let mut config = AppConfig::default();
        config.pinned_chat_webhook_url =
            Some("https://discord.com/api/webhooks/1/token".to_string());
        let state = test_state(config);
        {
            let mut publisher = lock(&state.publisher);
            publisher.discord.connection = DiscordConnectionState::Connected;
            publisher
                .known_channel_guilds
                .insert("111".to_string(), Some("900".to_string()));
        }
        let publisher = lock(&state.publisher);
        let config = state.config_snapshot();
        // Webhook route for a guild channel works without a bot token.
        assert_eq!(
            send_capability_for(&publisher, &config, Some("111"), false),
            SendCapability::Ready
        );
    }

    #[test]
    fn send_chat_message_fails_fast_without_bot_token() {
        let mut config = AppConfig::default();
        config.pinned_chat_channel_id = Some("111".to_string());
        let state = test_state(config);
        if state.has_bot_token() {
            // Host environment provides DISCORD_BOT_TOKEN; absence cannot be asserted.
            return;
        }
        let _ = state.app.take_recorded();
        let error = state
            .send_chat_message(None, "hello".to_string(), None)
            .unwrap_err();
        assert_eq!(error, BOT_TOKEN_MISSING_MESSAGE);
        let recorded = state.app.take_recorded();
        let result = recorded
            .iter()
            .find(|(name, _)| name == EVENT_MESSAGE_SEND_RESULT)
            .map(|(_, payload)| payload.clone())
            .expect("message-send-result must be emitted");
        assert_eq!(result["ok"], serde_json::json!(false));
        assert_eq!(result["error"]["code"], serde_json::json!("notConfigured"));
        assert_eq!(
            result["error"]["message"],
            serde_json::json!(BOT_TOKEN_MISSING_MESSAGE)
        );
        assert_eq!(
            lock(&state.publisher)
                .last_send_error
                .as_ref()
                .map(|error| error.code),
            Some(MessageSendErrorCode::NotConfigured)
        );
    }

    #[test]
    fn discord_voice_payload_carries_participants_and_count() {
        let state = test_state(AppConfig::default());
        let participants = vec![
            participant("u1", "Alice", false),
            participant("u2", "Bob", true),
        ];
        state.set_voice_participants(participants.clone());
        let payload = state.publish_discord(DiscordConnectionState::Connected, false, false, None);
        assert_eq!(payload.voice_member_count, 2);
        assert_eq!(payload.voice_participants, participants);
        assert!(payload.channel.is_none());
    }

    #[test]
    fn voice_participant_changes_emit_once() {
        let state = test_state(AppConfig::default());
        let initial = vec![participant("u1", "Alice", false)];
        let _ = state.app.take_recorded();

        state.set_voice_participants(initial.clone());
        assert_eq!(event_count(&state, EVENT_DISCORD_VOICE_CHANGED), 1);

        // Identical list → no event.
        state.set_voice_participants(initial);
        assert_eq!(event_count(&state, EVENT_DISCORD_VOICE_CHANGED), 0);

        // Speaking flag flips → one event.
        state.update_voice_speaking("u1", true);
        assert_eq!(event_count(&state, EVENT_DISCORD_VOICE_CHANGED), 1);
        state.update_voice_speaking("u1", true);
        assert_eq!(event_count(&state, EVENT_DISCORD_VOICE_CHANGED), 0);
        state.update_voice_speaking("missing", true);
        assert_eq!(event_count(&state, EVENT_DISCORD_VOICE_CHANGED), 0);

        // Upsert unchanged → no event; changed name → one event.
        state.upsert_voice_participant_preserving_speaking(participant("u1", "Alice", false));
        assert_eq!(event_count(&state, EVENT_DISCORD_VOICE_CHANGED), 0);
        state.upsert_voice_participant_preserving_speaking(participant("u2", "Bob", false));
        assert_eq!(event_count(&state, EVENT_DISCORD_VOICE_CHANGED), 1);

        state.remove_voice_participant("u2");
        assert_eq!(event_count(&state, EVENT_DISCORD_VOICE_CHANGED), 1);
        state.remove_voice_participant("u2");
        assert_eq!(event_count(&state, EVENT_DISCORD_VOICE_CHANGED), 0);

        state.clear_voice_participants();
        assert_eq!(event_count(&state, EVENT_DISCORD_VOICE_CHANGED), 1);
        state.clear_voice_participants();
        assert_eq!(event_count(&state, EVENT_DISCORD_VOICE_CHANGED), 0);
    }

    #[test]
    fn mini_chat_view_sets_direct_send_chord() {
        let mut config = AppConfig::default();
        config.pinned_chat_channel_id = Some("111".to_string());
        let chord = KeyChord::new(&[KeybindModifier::Ctrl, KeybindModifier::Shift], "KeyT");
        config.keybinds.direct_send_chat = Some(chord.clone());
        let state = test_state(config);
        let view = state.mini_chat_view();
        assert_eq!(view.channel_id.as_deref(), Some("111"));
        assert_eq!(view.direct_send_chord, Some(chord));
    }

    #[test]
    fn save_settings_pinned_chat_height_preset_round_trips() {
        use crate::contract::PinnedChatHeightPreset;

        let state = test_state(AppConfig::default());
        assert_eq!(
            state.settings_state().pinned_chat_height_preset,
            PinnedChatHeightPreset::Standard
        );
        assert_eq!(
            state.snapshot().pinned_chat_height_preset,
            PinnedChatHeightPreset::Standard
        );

        let saved = state
            .save_settings(SettingsPatch {
                pinned_chat_height_preset: Some(PinnedChatHeightPreset::Tall),
                ..SettingsPatch::default()
            })
            .unwrap();
        assert_eq!(
            saved.pinned_chat_height_preset,
            PinnedChatHeightPreset::Tall
        );
        assert_eq!(
            lock(&state.config).pinned_chat_height_preset,
            PinnedChatHeightPreset::Tall
        );
        assert_eq!(
            state.snapshot().pinned_chat_height_preset,
            PinnedChatHeightPreset::Tall
        );

        let saved = state
            .save_settings(SettingsPatch {
                pinned_chat_height_preset: Some(PinnedChatHeightPreset::Compact),
                ..SettingsPatch::default()
            })
            .unwrap();
        assert_eq!(
            saved.pinned_chat_height_preset,
            PinnedChatHeightPreset::Compact
        );
        assert_eq!(saved.pinned_chat_height_preset.height_px(), 112.0);
    }

    #[test]
    fn upsert_participant_preserves_speaking_and_other_members() {
        let state = test_state(AppConfig::default());
        state.set_voice_participants(vec![
            participant("u1", "Alice", true),
            participant("u2", "Bob", false),
        ]);
        let _ = state.app.take_recorded();

        // VOICE_STATE_UPDATE style payload: speaking always false, but the
        // existing speaking flag must survive.
        state.upsert_voice_participant_preserving_speaking(participant("u1", "Alice", false));
        let snapshot = state.snapshot();
        assert_eq!(snapshot.voice_member_count, 2);
        let alice = snapshot
            .voice_participants
            .iter()
            .find(|item| item.user_id == "u1")
            .unwrap();
        assert!(alice.speaking);
        assert!(snapshot
            .voice_participants
            .iter()
            .any(|item| item.user_id == "u2" && !item.speaking));
        assert!(state.has_voice_participant("u2"));
        assert!(!state.has_voice_participant("missing"));
    }
}
