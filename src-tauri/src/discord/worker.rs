use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tauri::AppHandle;

use crate::channels::DiscordChannelInfo;
use crate::config::SavedVoiceChannel;
use crate::contract::{
    DiscordChannel, DiscordConnectionState, MessageSendError, MessageSendErrorCode,
    PresenceSource, PresenceStatus, VoiceParticipantView,
};
use crate::state::AppState;

use super::auth::{self, TokenExchangeError};
use super::env::{load_credentials, DiscordCredentials};
use super::ipc::{self, IpcStream};
use super::messages;
use super::protocol::{
    has_message_read_scope, HandshakePayload, RpcFrame, RpcRequest, CMD_AUTHENTICATE,
    CMD_AUTHORIZE, CMD_GET_CHANNEL, CMD_GET_CHANNELS, CMD_GET_GUILD,
    CMD_GET_SELECTED_VOICE_CHANNEL, CMD_GET_VOICE_SETTINGS, CMD_SELECT_VOICE_CHANNEL,
    CMD_SET_VOICE_SETTINGS, CMD_SUBSCRIBE, CMD_UNSUBSCRIBE, EVT_MESSAGE_CREATE, EVT_MESSAGE_DELETE,
    EVT_MESSAGE_UPDATE, EVT_READY, EVT_PRESENCE_UPDATE, EVT_SPEAKING_START,
    EVT_SPEAKING_STOP, EVT_VOICE_CHANNEL_SELECT, EVT_VOICE_STATE_CREATE,
    EVT_VOICE_STATE_DELETE, EVT_VOICE_STATE_UPDATE,
    EVT_VOICE_SETTINGS_UPDATE, OP_CLOSE, OP_FRAME, OP_HANDSHAKE, OP_PING, OP_PONG, RPC_SCOPES,
};
use super::send::{
    MessageSendAdapter, RestMessageAdapter, SendMessageRequest, WebhookMessageAdapter,
};

pub const RECONNECT_BASE_MS: u64 = 500;
pub const RECONNECT_MAX_MS: u64 = 15_000;

const SLEEP_SLICE_MS: u64 = 100;

#[derive(Debug, Clone)]
pub enum DiscordRequest {
    ToggleMute,
    ToggleDeafen,
    JoinChannel { channel_id: String },
    LeaveVoiceChannel,
    RefreshChannels { channel_ids: Vec<String> },
    SyncGuildChannels { guild_id: String },
    SendMessage(SendMessageRequest),
    SubscribeChannel { channel_id: String },
    UnsubscribeChannel { channel_id: String },
    RequestReauth,
    Shutdown,
}

#[derive(Debug, Clone)]
enum PendingFetch {
    ChannelForSelection {
        channel_id: String,
    },
    GuildForSelection {
        channel_id: String,
        name: String,
        guild_id: String,
        member_count: Option<u32>,
    },
    GuildChannels {
        guild_id: String,
        guild_name: Option<String>,
    },
    ChannelMeta {
        channel_id: String,
    },
    /// Refreshes the active voice channel's participant list from `GET_CHANNEL`
    /// (used when `SPEAKING_START` names a user not yet in the roster).
    ChannelParticipants {
        channel_id: String,
        speaking_user_id: Option<String>,
    },
}

#[derive(Clone)]
struct VoiceMirror {
    connection: DiscordConnectionState,
    muted: bool,
    deafened: bool,
    channel: Option<DiscordChannel>,
}

struct SharedState {
    writer: Mutex<Option<IpcStream>>,
    voice: Mutex<VoiceMirror>,
    pending: Mutex<HashMap<String, PendingFetch>>,
    current_user_id: Mutex<Option<String>>,
    nonces: AtomicU64,
    subscribed_message_channels: Mutex<HashSet<String>>,
    /// Voice channel the current session is subscribed to for
    /// `VOICE_STATE_*` / `SPEAKING_*` events. Reset to `None` on every new
    /// RPC session (subscriptions die with the pipe).
    subscribed_voice_channel_id: Mutex<Option<String>>,
}

impl SharedState {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            writer: Mutex::new(None),
            voice: Mutex::new(VoiceMirror {
                connection: DiscordConnectionState::Disconnected {
                    message: "Discord worker not started".to_string(),
                },
                muted: false,
                deafened: false,
                channel: None,
            }),
            pending: Mutex::new(HashMap::new()),
            current_user_id: Mutex::new(None),
            nonces: AtomicU64::new(1),
            subscribed_message_channels: Mutex::new(HashSet::new()),
            subscribed_voice_channel_id: Mutex::new(None),
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn next_nonce(shared: &SharedState) -> String {
    shared.nonces.fetch_add(1, Ordering::Relaxed).to_string()
}

fn publish_voice(state: &Arc<AppState>, shared: &SharedState, update: impl FnOnce(&mut VoiceMirror)) {
    let snapshot = {
        let mut voice = lock(&shared.voice);
        update(&mut voice);
        voice.clone()
    };
    state.publish_discord(
        snapshot.connection,
        snapshot.muted,
        snapshot.deafened,
        snapshot.channel,
    );
}

fn publish_disconnected(state: &Arc<AppState>, shared: &SharedState, message: String) {
    publish_voice(state, shared, |voice| {
        voice.connection = DiscordConnectionState::Disconnected { message };
    });
    state.clear_voice_participants();
    reconcile_voice_subscriptions(shared, None);
}

fn build_request(cmd: &str, args: Value, nonce: String) -> Result<Value, String> {
    build_request_with_event(cmd, None, args, nonce)
}

fn build_request_with_event<'a>(
    cmd: &'a str,
    evt: Option<&'a str>,
    args: Value,
    nonce: String,
) -> Result<Value, String> {
    let request = RpcRequest { cmd, evt, args, nonce };
    serde_json::to_value(request).map_err(|error| format!("failed to serialize request: {error}"))
}

fn voice_state_count(data: &Value) -> Option<u32> {
    data.get("voice_states")
        .and_then(Value::as_array)
        .map(|states| states.len() as u32)
}

/// Writes a request without tracking a response. Used for fire-and-forget
/// commands such as `SET_VOICE_SETTINGS` and `SELECT_VOICE_CHANNEL`.
fn send_request(shared: &SharedState, cmd: &str, args: Value) -> Result<(), String> {
    send_event_request(shared, cmd, None, args)
}

fn send_event_request(
    shared: &SharedState,
    cmd: &str,
    evt: Option<&str>,
    args: Value,
) -> Result<(), String> {
    let nonce = next_nonce(shared);
    let payload = build_request_with_event(cmd, evt, args, nonce)?;
    let mut slot = lock(&shared.writer);
    match slot.as_mut() {
        Some(writer) => {
            ipc::write_frame(writer, OP_FRAME, &payload).map_err(|error| error.to_string())
        }
        None => Err("Discord connection lost".to_string()),
    }
}

/// Registers a pending fetch before writing the request so the reader loop can
/// resolve the response. Never holds the pending lock while locking the writer.
fn send_request_with_pending(
    shared: &SharedState,
    cmd: &str,
    args: Value,
    pending: PendingFetch,
) -> Result<(), String> {
    let nonce = next_nonce(shared);
    let payload = build_request(cmd, args, nonce.clone())?;
    lock(&shared.pending).insert(nonce.clone(), pending);

    let write_result = {
        let mut slot = lock(&shared.writer);
        match slot.as_mut() {
            Some(writer) => {
                ipc::write_frame(writer, OP_FRAME, &payload).map_err(|error| error.to_string())
            }
            None => Err("Discord connection lost".to_string()),
        }
    };

    if write_result.is_err() {
        lock(&shared.pending).remove(&nonce);
    }
    write_result
}

fn is_connected(shared: &SharedState) -> bool {
    lock(&shared.writer).is_some()
}

fn fallback_channel_for(state: &Arc<AppState>, channel_id: &str) -> DiscordChannel {
    match state.saved_channel(channel_id) {
        Some(saved) => DiscordChannel {
            id: saved.id,
            name: saved.name,
            guild_id: saved.guild_id,
        },
        None => DiscordChannel {
            id: channel_id.to_string(),
            name: channel_id.to_string(),
            guild_id: None,
        },
    }
}

#[derive(Debug)]
enum RequestError {
    Io(String),
    Closed(i64, String),
}

fn parse_close(value: &Value) -> (i64, String) {
    let code = value
        .get("code")
        .and_then(Value::as_i64)
        .or_else(|| value.get("data").and_then(|data| data.get("code")).and_then(Value::as_i64))
        .unwrap_or(0);
    let message = value
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| {
            value
                .get("data")
                .and_then(|data| data.get("message"))
                .and_then(Value::as_str)
        })
        .unwrap_or("")
        .to_string();
    (code, message)
}

fn close_message(value: &Value) -> String {
    let (code, message) = parse_close(value);
    if message.is_empty() {
        format!("Discord closed the connection (code {code})")
    } else {
        format!("Discord closed the connection (code {code}: {message})")
    }
}

fn frame_is_error(frame: &RpcFrame) -> bool {
    frame.evt.as_deref() == Some("ERROR") || frame.code.is_some() || frame.message.is_some()
}

fn frame_error_text(frame: &RpcFrame) -> String {
    let code = frame
        .code
        .or_else(|| frame.data.get("code").and_then(Value::as_i64));
    let message = frame
        .message
        .clone()
        .or_else(|| frame.data.get("message").and_then(Value::as_str).map(str::to_string));
    match (code, message) {
        (Some(code), Some(message)) => format!("{message} (code {code})"),
        (Some(code), None) => format!("code {code}"),
        (None, Some(message)) => message,
        (None, None) => "unknown error".to_string(),
    }
}

/// Accepts `{ "channels": [...] }` (the real Discord desktop shape) and, for
/// compatibility, a bare `[ ... ]` array. Returns None when neither is present.
/// Keeps voice channels (`type == 2`) and sorts by `position` ascending.
fn parse_guild_channels(data: &Value) -> Option<Vec<DiscordChannelInfo>> {
    let array = data
        .get("channels")
        .and_then(Value::as_array)
        .or_else(|| data.as_array())?;
    let mut channels: Vec<DiscordChannelInfo> = array
        .iter()
        .filter_map(|item| {
            let channel_type = item.get("type").and_then(Value::as_i64)?;
            if channel_type != 2 {
                return None;
            }
            let id = item.get("id")?.as_str()?.to_string();
            if id.is_empty() {
                return None;
            }
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let position = item.get("position").and_then(Value::as_i64).unwrap_or(0);
            Some(DiscordChannelInfo { id, name, position })
        })
        .collect();
    channels.sort_by_key(|channel| channel.position);
    Some(channels)
}

fn parse_channel(data: &Value) -> Option<DiscordChannel> {
    if data.is_null() {
        return None;
    }
    let id = data.get("id")?.as_str()?.to_string();
    if id.is_empty() {
        return None;
    }
    let name = data.get("name")?.as_str()?.to_string();
    let guild_id = data
        .get("guild_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    Some(DiscordChannel {
        id,
        name,
        guild_id,
    })
}

fn do_handshake(
    stream: &mut IpcStream,
    creds: &DiscordCredentials,
) -> Result<Value, RequestError> {
    let payload = serde_json::to_value(HandshakePayload {
        v: 1,
        client_id: &creds.client_id,
    })
    .map_err(|error| RequestError::Io(format!("failed to serialize handshake: {error}")))?;

    ipc::write_frame(stream, OP_HANDSHAKE, &payload)
        .map_err(|error| RequestError::Io(error.to_string()))?;

    loop {
        let (opcode, value) =
            ipc::read_frame(stream).map_err(|error| RequestError::Io(error.to_string()))?;
        match opcode {
            OP_FRAME => {
                let frame: RpcFrame = serde_json::from_value(value)
                    .map_err(|error| RequestError::Io(format!("invalid frame: {error}")))?;
                if frame.evt.as_deref() == Some(EVT_READY) {
                    return Ok(frame.data);
                }
                if frame_is_error(&frame) {
                    return Err(RequestError::Closed(
                        frame.code.unwrap_or(0),
                        frame_error_text(&frame),
                    ));
                }
            }
            OP_PING => {
                ipc::write_frame(stream, OP_PONG, &value)
                    .map_err(|error| RequestError::Io(error.to_string()))?;
            }
            OP_CLOSE => {
                let (code, message) = parse_close(&value);
                return Err(RequestError::Closed(code, message));
            }
            _ => {}
        }
    }
}

fn rpc_call_sync(
    stream: &mut IpcStream,
    shared: &SharedState,
    cmd: &str,
    args: Value,
) -> Result<RpcFrame, RequestError> {
    rpc_call_sync_with_event(stream, shared, cmd, None, args)
}

fn rpc_call_sync_with_event(
    stream: &mut IpcStream,
    shared: &SharedState,
    cmd: &str,
    evt: Option<&str>,
    args: Value,
) -> Result<RpcFrame, RequestError> {
    let nonce = next_nonce(shared);
    let payload =
        build_request_with_event(cmd, evt, args, nonce.clone()).map_err(RequestError::Io)?;
    ipc::write_frame(stream, OP_FRAME, &payload)
        .map_err(|error| RequestError::Io(error.to_string()))?;

    loop {
        let (opcode, value) =
            ipc::read_frame(stream).map_err(|error| RequestError::Io(error.to_string()))?;
        match opcode {
            OP_FRAME => {
                let frame: RpcFrame = serde_json::from_value(value)
                    .map_err(|error| RequestError::Io(format!("invalid frame: {error}")))?;
                if frame.nonce.as_deref() == Some(nonce.as_str()) {
                    return Ok(frame);
                }
                if frame.evt.as_deref() == Some("ERROR") && frame.nonce.is_none() {
                    return Ok(frame);
                }
            }
            OP_PING => {
                ipc::write_frame(stream, OP_PONG, &value)
                    .map_err(|error| RequestError::Io(error.to_string()))?;
            }
            OP_CLOSE => {
                let (code, message) = parse_close(&value);
                return Err(RequestError::Closed(code, message));
            }
            _ => {}
        }
    }
}

fn credentials_malformed(creds: &DiscordCredentials) -> bool {
    creds.client_id.is_empty() || !creds.client_id.chars().all(|c| c.is_ascii_digit())
}

fn map_request_error(error: RequestError, creds: &DiscordCredentials) -> SessionEnd {
    match error {
        RequestError::Closed(code, message) => {
            if code == 4000 && credentials_malformed(creds) {
                SessionEnd::Fatal(format!(
                    "DISCORD_CLIENT_ID was rejected by Discord (code {code}: {message})"
                ))
            } else {
                SessionEnd::Transient(format!(
                    "Discord closed the connection (code {code}: {message})"
                ))
            }
        }
        RequestError::Io(message) => SessionEnd::Transient(format!("Discord connection lost: {message}")),
    }
}

enum SessionEnd {
    Fatal(String),
    Transient(String),
}

struct VoiceSeed {
    muted: bool,
    deafened: bool,
    channel: Option<DiscordChannel>,
    member_count: Option<u32>,
    guild_name: Option<String>,
    /// Participants parsed from the seed `GET_CHANNEL` response.
    participants: Vec<VoiceParticipantView>,
    scopes: Vec<String>,
    message_stream_available: bool,
    stream_unavailable_reason: Option<String>,
}

fn parse_user(value: &Value) -> Option<(String, String, Option<String>)> {
    let user = value.get("user").unwrap_or(value);
    let id = user
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())?
        .to_string();
    let username = user
        .get("username")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .unwrap_or("You")
        .to_string();
    let avatar_url = user
        .get("avatar_url")
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
        .map(str::to_string)
        .or_else(|| {
            let avatar = user
                .get("avatar")
                .and_then(Value::as_str)
                .filter(|hash| !hash.is_empty())?;
            Some(format!(
                "https://cdn.discordapp.com/avatars/{id}/{avatar}.png"
            ))
        });
    Some((id, username, avatar_url))
}

fn update_current_user(
    state: &Arc<AppState>,
    shared: &SharedState,
    value: &Value,
) -> bool {
    let Some((id, name, avatar_url)) = parse_user(value) else {
        return false;
    };
    {
        let mut slot = lock(&shared.current_user_id);
        *slot = Some(id.clone());
    }
    state.set_current_user(id, name, avatar_url);
    true
}

fn voice_participant_from_value(value: &Value) -> Option<crate::contract::VoiceParticipantView> {
    let user = value.get("user").unwrap_or(value);
    let user_id = user
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| value.get("user_id").and_then(Value::as_str))
        .filter(|id| !id.is_empty())?
        .to_string();
    let display_name = user
        .get("global_name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .or_else(|| user.get("username").and_then(Value::as_str))
        .unwrap_or("Unknown")
        .to_string();
    let avatar_url = if let Some(avatar) = user
        .get("avatar")
        .and_then(Value::as_str)
        .filter(|avatar| !avatar.is_empty())
    {
        let extension = if avatar.starts_with("a_") { "gif" } else { "png" };
        Some(format!(
            "https://cdn.discordapp.com/avatars/{user_id}/{avatar}.{extension}?size=64"
        ))
    } else {
        let discriminator = user
            .get("discriminator")
            .and_then(Value::as_str)
            .unwrap_or("0");
        let index = discriminator.parse::<u32>().unwrap_or(0) % 5;
        Some(format!(
            "https://cdn.discordapp.com/embed/avatars/{index}.png"
        ))
    };
    let voice_state = value.get("voice_state").unwrap_or(value);
    let streaming = voice_state
        .get("self_stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some(crate::contract::VoiceParticipantView {
        user_id,
        display_name,
        avatar_url,
        speaking: false,
        streaming,
    })
}

fn voice_channel_participants(channel_data: &Value) -> Vec<crate::contract::VoiceParticipantView> {
    let voice_states = channel_data
        .get("voice_states")
        .and_then(Value::as_array)
        .or_else(|| channel_data.get("voiceStates").and_then(Value::as_array))
        .cloned()
        .unwrap_or_default();
    let mut participants: Vec<crate::contract::VoiceParticipantView> = voice_states
        .iter()
        .filter_map(voice_participant_from_value)
        .collect();
    participants.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    participants.dedup_by(|a, b| a.user_id == b.user_id);
    participants
}

fn voice_subscription_args(channel_id: &str) -> Value {
    json!({ "channel_id": channel_id })
}

const VOICE_SUBSCRIPTION_EVENTS: [&str; 5] = [
    EVT_VOICE_STATE_CREATE,
    EVT_VOICE_STATE_UPDATE,
    EVT_VOICE_STATE_DELETE,
    EVT_SPEAKING_START,
    EVT_SPEAKING_STOP,
];

/// Returns the `(previous, next)` transition to apply when the tracked voice
/// subscription differs from the active channel, or `None` when the current
/// subscription already targets the active channel.
fn voice_subscription_transition(
    current: Option<&str>,
    active: Option<&str>,
) -> Option<(Option<String>, Option<String>)> {
    if current == active {
        None
    } else {
        Some((current.map(str::to_string), active.map(str::to_string)))
    }
}

/// Voice subscriptions do not survive an RPC reconnect; call at the start of
/// every new session so the seed channel is (re)subscribed exactly once.
fn reset_voice_subscription(shared: &SharedState) {
    *lock(&shared.subscribed_voice_channel_id) = None;
}

/// Returns true when a `VOICE_STATE_CREATE`/`UPDATE` payload belongs to the
/// active voice channel. Updates for other channels (or explicit null
/// `channel_id`, i.e. a user who left) must not be merged into the roster.
fn voice_state_belongs_to_channel(data: &Value, active_channel_id: Option<&str>) -> bool {
    match data.get("channel_id") {
        Some(Value::String(channel_id)) => active_channel_id == Some(channel_id.as_str()),
        Some(_) => false,
        None => active_channel_id.is_some(),
    }
}

/// Marks `user_id` as speaking in a freshly fetched participant list. Returns
/// true when the user was found.
fn mark_speaking_in_participants(
    participants: &mut [VoiceParticipantView],
    user_id: &str,
) -> bool {
    match participants
        .iter_mut()
        .find(|participant| participant.user_id == user_id)
    {
        Some(participant) => {
            participant.speaking = true;
            true
        }
        None => false,
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn establish_session(
    app: &AppHandle,
    state: &Arc<AppState>,
    shared: &SharedState,
    creds: &DiscordCredentials,
    stream: &mut IpcStream,
) -> Result<VoiceSeed, SessionEnd> {
    // Every new pipe starts with no voice subscriptions.
    reset_voice_subscription(shared);
    let ready_data = do_handshake(stream, creds).map_err(|error| map_request_error(error, creds))?;
    eprintln!("[discord] handshake ok");
    let mut granted_scopes: Vec<String> = Vec::new();
    update_current_user(state, shared, &ready_data);

    publish_voice(state, shared, |voice| {
        voice.connection = DiscordConnectionState::Authorizing;
    });

    let mut authenticated = false;

    if let Some(mut token) = auth::load_token(app) {
        let mut token_usable = true;
        let needs_refresh =
            token.expires_at_ms != 0 && now_ms().saturating_add(60_000) >= token.expires_at_ms;

        if needs_refresh {
            if let Some(refresh) = token.refresh_token.clone() {
                match auth::refresh_token(creds, &refresh) {
                    Ok(refreshed) => {
                        if let Err(error) = auth::save_token(app, &refreshed) {
                            eprintln!("[discord] error: failed to save refreshed token: {error}");
                        }
                        token = refreshed;
                    }
                    Err(TokenExchangeError::MissingClientSecret) => {
                        return Err(SessionEnd::Fatal(
                            "DISCORD_CLIENT_SECRET is required to refresh the Discord token"
                                .to_string(),
                        ));
                    }
                    Err(error) => {
                        eprintln!("[discord] error: token refresh failed: {error}");
                        auth::clear_token(app);
                        token_usable = false;
                    }
                }
            } else {
                auth::clear_token(app);
                token_usable = false;
            }
        }

        if token_usable {
            eprintln!("[discord] authenticating");
            let frame = rpc_call_sync(
                stream,
                shared,
                CMD_AUTHENTICATE,
                json!({ "access_token": token.access_token.clone() }),
            )
            .map_err(|error| map_request_error(error, creds))?;

            if frame_is_error(&frame) {
                eprintln!(
                    "[discord] error: cached token rejected: {} (frame: {frame:?})",
                    frame_error_text(&frame)
                );
                auth::clear_token(app);
            } else {
                authenticated = true;
                granted_scopes = token.scopes.clone();
                update_current_user(state, shared, &frame.data);
            }
        }
    }

    if !authenticated {
        eprintln!("[discord] authorizing");
        let authorize_result = {
            if let Err(error) = stream.set_timeout(Some(ipc::AUTHORIZE_TIMEOUT)) {
                eprintln!("[discord] error: failed to set authorize timeout: {error}");
            }
            let result = rpc_call_sync(
                stream,
                shared,
                CMD_AUTHORIZE,
                json!({
                    "client_id": creds.client_id.as_str(),
                    "scopes": RPC_SCOPES,
                }),
            );
            if let Err(error) = stream.set_timeout(Some(ipc::SETUP_TIMEOUT)) {
                eprintln!("[discord] error: failed to reset RPC timeout: {error}");
            }
            result
        };
        let frame = authorize_result.map_err(|error| map_request_error(error, creds))?;

        if frame_is_error(&frame) {
            eprintln!(
                "[discord] error: AUTHORIZE failed: {} (frame: {frame:?})",
                frame_error_text(&frame)
            );
            return Err(SessionEnd::Transient(format!(
                "Discord authorization failed: {}",
                frame_error_text(&frame)
            )));
        }

        let code = frame
            .data
            .get("code")
            .and_then(Value::as_str)
            .filter(|code| !code.is_empty())
            .ok_or_else(|| {
                eprintln!(
                    "[discord] error: AUTHORIZE response missing code (frame: {frame:?})"
                );
                SessionEnd::Transient(
                    "Discord authorization response did not include a code".to_string(),
                )
            })?
            .to_string();

        let token = match auth::exchange_code(creds, &code) {
            Ok(token) => token,
            Err(TokenExchangeError::MissingClientSecret) => {
                eprintln!(
                    "[discord] error: DISCORD_CLIENT_SECRET is required to exchange the authorization code"
                );
                return Err(SessionEnd::Fatal(
                    "DISCORD_CLIENT_SECRET is required to exchange the authorization code"
                        .to_string(),
                ));
            }
            Err(error) => {
                eprintln!("[discord] error: token exchange failed: {error}");
                return Err(SessionEnd::Transient(format!(
                    "Discord token exchange failed: {error}"
                )));
            }
        };

        if let Err(error) = auth::save_token(app, &token) {
            eprintln!("[discord] error: failed to save token: {error}");
        }
        granted_scopes = token.scopes.clone();

        eprintln!("[discord] authenticating");
        let frame = rpc_call_sync(
            stream,
            shared,
            CMD_AUTHENTICATE,
            json!({ "access_token": token.access_token.clone() }),
        )
        .map_err(|error| map_request_error(error, creds))?;

        if frame_is_error(&frame) {
            eprintln!(
                "[discord] error: AUTHENTICATE failed: {} (frame: {frame:?})",
                frame_error_text(&frame)
            );
            auth::clear_token(app);
            return Err(SessionEnd::Transient(format!(
                "Discord authentication failed: {}",
                frame_error_text(&frame)
            )));
        }
        update_current_user(state, shared, &frame.data);
    }

    for event in [EVT_VOICE_SETTINGS_UPDATE, EVT_VOICE_CHANNEL_SELECT] {
        let frame = rpc_call_sync_with_event(
            stream,
            shared,
            CMD_SUBSCRIBE,
            Some(event),
            json!({}),
        )
        .map_err(|error| map_request_error(error, creds))?;
        if frame_is_error(&frame) {
            eprintln!(
                "[discord] error: SUBSCRIBE {event} failed: {} (frame: {frame:?})",
                frame_error_text(&frame)
            );
            return Err(SessionEnd::Transient(format!(
                "Discord subscription failed for {event}: {}",
                frame_error_text(&frame)
            )));
        }
    }

    let mut message_stream_available = false;
    let mut stream_unavailable_reason: Option<String> = None;
    if has_message_read_scope(&granted_scopes) {
        // Channel subscriptions are established from pinned/current voice
        // channels after the session's voice seed is known.
        message_stream_available = true;
    } else {
        stream_unavailable_reason = Some("missingScope".to_string());
        eprintln!("[discord] message stream unavailable: token lacks messages.read scope");
    }

    if let Some(self_user_id) = shared
        .current_user_id
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
    {
        match rpc_call_sync_with_event(
            stream,
            shared,
            CMD_SUBSCRIBE,
            Some(EVT_PRESENCE_UPDATE),
            presence_subscription_args(&self_user_id),
        ) {
            Ok(frame) if frame_is_error(&frame) => {
                eprintln!(
                    "[discord] presence subscription unavailable (continuing): {}",
                    frame_error_text(&frame)
                );
            }
            Ok(_) => {}
            Err(error) => return Err(map_request_error(error, creds)),
        }
    } else {
        eprintln!("[discord] presence subscription unavailable: authenticated user id missing");
    }

    let settings = rpc_call_sync(stream, shared, CMD_GET_VOICE_SETTINGS, json!({}))
        .map_err(|error| map_request_error(error, creds))?;
    let (muted, deafened) = if frame_is_error(&settings) {
        (false, false)
    } else {
        (
            settings
                .data
                .get("mute")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            settings
                .data
                .get("deaf")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        )
    };

    let selected = rpc_call_sync(stream, shared, CMD_GET_SELECTED_VOICE_CHANNEL, json!({}))
        .map_err(|error| map_request_error(error, creds))?;
    let mut channel = if frame_is_error(&selected) {
        None
    } else {
        parse_channel(&selected.data)
    };
    let mut member_count = None;
    let mut guild_name = None;
    let mut participants: Vec<VoiceParticipantView> = Vec::new();

    if let Some(current) = channel.clone() {
        let channel_frame = rpc_call_sync(
            stream,
            shared,
            CMD_GET_CHANNEL,
            json!({ "channel_id": current.id }),
        )
        .map_err(|error| map_request_error(error, creds))?;
        let mut resolved = current;
        if frame_is_error(&channel_frame) {
            eprintln!(
                "[discord] error: GET_CHANNEL failed during seed: {} (frame: {channel_frame:?})",
                frame_error_text(&channel_frame)
            );
        } else {
            if let Some(parsed) = parse_channel(&channel_frame.data) {
                resolved = parsed;
            }
            member_count = voice_state_count(&channel_frame.data);
            participants = voice_channel_participants(&channel_frame.data);
        }

        if let Some(guild_id) = resolved.guild_id.clone().filter(|id| !id.is_empty()) {
            let guild_frame = rpc_call_sync(
                stream,
                shared,
                CMD_GET_GUILD,
                json!({ "guild_id": guild_id }),
            )
            .map_err(|error| map_request_error(error, creds))?;
            if frame_is_error(&guild_frame) {
                eprintln!(
                    "[discord] error: GET_GUILD failed during seed: {} (frame: {guild_frame:?})",
                    frame_error_text(&guild_frame)
                );
            } else {
                guild_name = guild_frame
                    .data
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .map(str::to_string);
            }
        }

        channel = Some(resolved);
    }

    Ok(VoiceSeed {
        muted,
        deafened,
        channel,
        member_count,
        guild_name,
        participants,
        scopes: granted_scopes,
        message_stream_available,
        stream_unavailable_reason,
    })
}

fn handle_pending_response(
    state: &Arc<AppState>,
    shared: &SharedState,
    pending: PendingFetch,
    frame: &RpcFrame,
) -> Result<(), String> {
    match pending {
        PendingFetch::ChannelForSelection { channel_id } => {
            if frame_is_error(frame) {
                eprintln!(
                    "[discord] error: GET_CHANNEL failed for {channel_id}: {}",
                    frame_error_text(frame)
                );
                let channel = fallback_channel_for(state, &channel_id);
                let reconciled_id = channel.id.clone();
                publish_voice(state, shared, |voice| voice.channel = Some(channel));
                reconcile_voice_subscriptions(shared, Some(&reconciled_id));
                reconcile_message_subscriptions(shared, state, Some(&reconciled_id));
                return Ok(());
            }
            let Some(channel) = parse_channel(&frame.data) else {
                eprintln!(
                    "[discord] error: GET_CHANNEL returned an invalid channel for {channel_id}"
                );
                let channel = fallback_channel_for(state, &channel_id);
                let reconciled_id = channel.id.clone();
                publish_voice(state, shared, |voice| voice.channel = Some(channel));
                reconcile_voice_subscriptions(shared, Some(&reconciled_id));
                reconcile_message_subscriptions(shared, state, Some(&reconciled_id));
                return Ok(());
            };
            let member_count = voice_state_count(&frame.data);
            let participants = voice_channel_participants(&frame.data);
            let reconciled_id = channel.id.clone();

            // Populate participants and subscriptions immediately; the guild
            // name lookup below is only enrichment.
            publish_voice(state, shared, |voice| voice.channel = Some(channel.clone()));
            state.set_voice_participants(participants);
            reconcile_voice_subscriptions(shared, Some(&reconciled_id));
            reconcile_message_subscriptions(shared, state, Some(&reconciled_id));

            if let Some(guild_id) = channel.guild_id.clone().filter(|id| !id.is_empty()) {
                let pending_guild = PendingFetch::GuildForSelection {
                    channel_id: channel.id.clone(),
                    name: channel.name.clone(),
                    guild_id: guild_id.clone(),
                    member_count,
                };
                if let Err(error) = send_request_with_pending(
                    shared,
                    CMD_GET_GUILD,
                    json!({ "guild_id": guild_id }),
                    pending_guild,
                ) {
                    let saved = SavedVoiceChannel {
                        id: channel.id.clone(),
                        name: channel.name.clone(),
                        guild_id: Some(guild_id),
                        guild_name: None,
                    };
                    state.record_joined_channel(saved, member_count);
                    return Err(format!("Discord connection lost: {error}"));
                }
            } else {
                let saved = SavedVoiceChannel {
                    id: channel.id,
                    name: channel.name,
                    guild_id: None,
                    guild_name: None,
                };
                state.record_joined_channel(saved, member_count);
            }
            Ok(())
        }
        PendingFetch::GuildForSelection {
            channel_id,
            name,
            guild_id,
            member_count,
        } => {
            let guild_name = if frame_is_error(frame) {
                eprintln!(
                    "[discord] error: GET_GUILD failed for {guild_id}: {}",
                    frame_error_text(frame)
                );
                None
            } else {
                frame
                    .data
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .map(str::to_string)
            };

            // The channel, participants, and subscriptions were already
            // published when GET_CHANNEL returned; this only enriches the
            // saved entry with the guild name.
            state.record_joined_channel(
                SavedVoiceChannel {
                    id: channel_id,
                    name,
                    guild_id: Some(guild_id.clone()),
                    guild_name: guild_name.clone(),
                },
                member_count,
            );
            // Sync the guild's live voice-channel list into config.guilds.
            if let Err(error) = send_request_with_pending(
                shared,
                CMD_GET_CHANNELS,
                json!({ "guild_id": guild_id }),
                PendingFetch::GuildChannels {
                    guild_id: guild_id.clone(),
                    guild_name,
                },
            ) {
                eprintln!(
                    "[discord] error: GET_CHANNELS failed to send for {guild_id}: {error}"
                );
            }
            Ok(())
        }
        PendingFetch::ChannelParticipants {
            channel_id,
            speaking_user_id,
        } => {
            if frame_is_error(frame) {
                eprintln!(
                    "[discord] error: GET_CHANNEL voice refresh failed for {channel_id}: {}",
                    frame_error_text(frame)
                );
                return Ok(());
            }
            let mut participants = voice_channel_participants(&frame.data);
            if let Some(user_id) = speaking_user_id.as_deref() {
                mark_speaking_in_participants(&mut participants, user_id);
            }
            let is_active = lock(&shared.voice)
                .channel
                .as_ref()
                .map(|channel| channel.id == channel_id)
                .unwrap_or(false);
            if is_active {
                state.set_voice_participants(participants);
            }
            Ok(())
        }
        PendingFetch::GuildChannels {
            guild_id,
            guild_name,
        } => {
            if frame_is_error(frame) {
                eprintln!(
                    "[discord] error: GET_CHANNELS failed for {guild_id}: {}",
                    frame_error_text(frame)
                );
                return Ok(());
            }
            let Some(live) = parse_guild_channels(&frame.data) else {
                eprintln!(
                    "[discord] error: GET_CHANNELS returned no channels array for {guild_id}"
                );
                return Ok(());
            };
            state.apply_guild_channels(&guild_id, guild_name.as_deref(), &live);
            state.refresh_visible_member_counts();
            Ok(())
        }
        PendingFetch::ChannelMeta { channel_id } => {
            if frame_is_error(frame) {
                eprintln!(
                    "[discord] error: GET_CHANNEL refresh failed for {channel_id}: {}",
                    frame_error_text(frame)
                );
                return Ok(());
            }
            if let Some(member_count) = voice_state_count(&frame.data) {
                state.set_channel_member_count(&channel_id, member_count);
            }
            Ok(())
        }
    }
}

fn reader_loop(state: &Arc<AppState>, shared: &SharedState, stream: &mut IpcStream) -> String {
    loop {
        match ipc::read_frame(stream) {
            Ok((OP_FRAME, value)) => {
                let frame: RpcFrame = match serde_json::from_value(value) {
                    Ok(frame) => frame,
                    Err(error) => {
                        eprintln!("[discord] error: ignoring invalid frame: {error}");
                        continue;
                    }
                };

                if let Some(event) = frame.evt.as_deref() {
                    match event {
                        EVT_VOICE_SETTINGS_UPDATE => {
                            let mute = frame.data.get("mute").and_then(Value::as_bool);
                            let deaf = frame.data.get("deaf").and_then(Value::as_bool);
                            if mute.is_some() || deaf.is_some() {
                                publish_voice(state, shared, |voice| {
                                    if let Some(mute) = mute {
                                        voice.muted = mute;
                                    }
                                    if let Some(deaf) = deaf {
                                        voice.deafened = deaf;
                                    }
                                });
                            }
                        }
                        EVT_VOICE_CHANNEL_SELECT => {
                            let channel_id = frame
                                .data
                                .get("channel_id")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let active_channel_id = lock(&shared.voice)
                                .channel
                                .as_ref()
                                .map(|channel| channel.id.clone());

                            // A redundant SELECT for the already-active channel
                            // is a no-op: keep participants and any in-flight
                            // selection fetches untouched.
                            if channel_id.is_empty()
                                || active_channel_id.as_deref() != Some(channel_id)
                            {
                                // A new selection supersedes any in-flight
                                // selection fetches while leaving member-count
                                // refreshes intact.
                                {
                                    let mut pending = lock(&shared.pending);
                                    pending.retain(|_, entry| {
                                        matches!(entry, PendingFetch::ChannelMeta { .. })
                                    });
                                }

                                if channel_id.is_empty() {
                                    publish_voice(state, shared, |voice| voice.channel = None);
                                    state.clear_voice_participants();
                                    reconcile_voice_subscriptions(shared, None);
                                    reconcile_message_subscriptions(shared, state, None);
                                } else if let Err(error) = send_request_with_pending(
                                    shared,
                                    CMD_GET_CHANNEL,
                                    json!({ "channel_id": channel_id }),
                                    PendingFetch::ChannelForSelection {
                                        channel_id: channel_id.to_string(),
                                    },
                                ) {
                                    return format!("Discord connection lost: {error}");
                                }
                            }
                        }
                        EVT_MESSAGE_CREATE => {
                            let current_user_id = lock(&shared.current_user_id).clone();
                            if let Some(message) = messages::parse_message(
                                &frame.data,
                                current_user_id.as_deref(),
                            ) {
                                if state.should_ingest_message(&message) {
                                    state.ingest_message(message);
                                }
                            }
                        }
                        EVT_MESSAGE_UPDATE => {
                            let current_user_id = lock(&shared.current_user_id).clone();
                            if let Some(message) = messages::parse_message(
                                &frame.data,
                                current_user_id.as_deref(),
                            ) {
                                state.apply_message_update(message);
                            }
                        }
                        EVT_MESSAGE_DELETE => {
                            let channel_id = frame
                                .data
                                .get("channel_id")
                                .and_then(Value::as_str)
                                .filter(|id| !id.is_empty());
                            let message_id = frame
                                .data
                                .get("message_id")
                                .and_then(Value::as_str)
                                .or_else(|| frame.data.get("id").and_then(Value::as_str));
                            if let Some(message_id) = message_id.filter(|id| !id.is_empty()) {
                                state.apply_message_delete(channel_id, message_id);
                            }
                        }
                        EVT_VOICE_STATE_CREATE | EVT_VOICE_STATE_UPDATE => {
                            // Mute/deafen/self_stream updates must never wipe or
                            // corrupt the roster: only merge payloads belonging
                            // to the active voice channel, and preserve the
                            // SPEAKING_* driven flag.
                            let active_channel_id = lock(&shared.voice)
                                .channel
                                .as_ref()
                                .map(|channel| channel.id.clone());
                            if voice_state_belongs_to_channel(
                                &frame.data,
                                active_channel_id.as_deref(),
                            ) {
                                if let Some(participant) =
                                    voice_participant_from_value(&frame.data)
                                {
                                    state.upsert_voice_participant_preserving_speaking(participant);
                                }
                            }
                        }
                        EVT_VOICE_STATE_DELETE => {
                            let user_id = frame
                                .data
                                .get("user")
                                .and_then(|user| user.get("id")
                                    .and_then(Value::as_str))
                                .or_else(|| frame.data.get("user_id").and_then(Value::as_str));
                            if let Some(user_id) = user_id.filter(|id| !id.is_empty()) {
                                state.remove_voice_participant(user_id);
                            }
                        }
                        EVT_SPEAKING_START => {
                            if let Some(user_id) = frame
                                .data
                                .get("user_id")
                                .and_then(Value::as_str)
                                .or_else(|| frame.data.get("user")
                                    .and_then(|user| user.get("id")
                                        .and_then(Value::as_str)))
                            {
                                if state.has_voice_participant(user_id) {
                                    state.update_voice_speaking(user_id, true);
                                } else {
                                    // Unknown speaker: refresh the active voice
                                    // channel's roster and mark them speaking
                                    // once the response lands.
                                    let active_channel_id = lock(&shared.voice)
                                        .channel
                                        .as_ref()
                                        .map(|channel| channel.id.clone());
                                    if let Some(channel_id) = active_channel_id {
                                        if let Err(error) = send_request_with_pending(
                                            shared,
                                            CMD_GET_CHANNEL,
                                            json!({ "channel_id": channel_id }),
                                            PendingFetch::ChannelParticipants {
                                                channel_id: channel_id.clone(),
                                                speaking_user_id: Some(user_id.to_string()),
                                            },
                                        ) {
                                            eprintln!(
                                                "[discord] error: GET_CHANNEL voice refresh failed to send for {channel_id}: {error}"
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        EVT_SPEAKING_STOP => {
                            if let Some(user_id) = frame
                                .data
                                .get("user_id")
                                .and_then(Value::as_str)
                                .or_else(|| frame.data.get("user")
                                    .and_then(|user| user.get("id")
                                        .and_then(Value::as_str)))
                            {
                                state.update_voice_speaking(user_id, false);
                            }
                        }
                        EVT_PRESENCE_UPDATE => {
                            if let Some(status) =
                                frame.data.get("status").and_then(Value::as_str)
                            {
                                let parsed = match status {
                                    "online" => Some(PresenceStatus::Online),
                                    "idle" => Some(PresenceStatus::Idle),
                                    "dnd" => Some(PresenceStatus::Dnd),
                                    "invisible" => Some(PresenceStatus::Invisible),
                                    "offline" => Some(PresenceStatus::Offline),
                                    _ => None,
                                };
                                if let Some(status) = parsed {
                                    state.publish_presence_status(status, PresenceSource::Rpc);
                                }
                            }
                        }
                        _ => {}
                    }
                }

                if let Some(nonce) = frame.nonce.as_deref() {
                    let pending = lock(&shared.pending).remove(nonce);
                    if let Some(pending) = pending {
                        if let Err(error) = handle_pending_response(state, shared, pending, &frame) {
                            return error;
                        }
                    }
                }
            }
            Ok((OP_PING, value)) => {
                let write_result = {
                    let mut slot = lock(&shared.writer);
                    match slot.as_mut() {
                        Some(writer) => ipc::write_frame(writer, OP_PONG, &value),
                        None => return "Discord connection lost".to_string(),
                    }
                };
                if let Err(error) = write_result {
                    return format!("Discord connection lost: {error}");
                }
            }
            Ok((OP_CLOSE, value)) => return close_message(&value),
            Ok(_) => {}
            Err(error) => {
                eprintln!("[discord] error: read failed: {error}");
                return "Discord connection lost".to_string();
            }
        }
    }
}

/// Sleeps for the current backoff interval in short slices so shutdown stays
/// responsive; returns true when shutdown was requested.
fn sleep_backoff(stop: &AtomicBool, backoff_ms: &mut u64) -> bool {
    let total = *backoff_ms;
    let mut remaining = total;
    while remaining > 0 {
        if stop.load(Ordering::SeqCst) {
            return true;
        }
        let slice = remaining.min(SLEEP_SLICE_MS);
        thread::sleep(Duration::from_millis(slice));
        remaining -= slice;
    }
    *backoff_ms = (*backoff_ms).saturating_mul(2).min(RECONNECT_MAX_MS);
    stop.load(Ordering::SeqCst)
}

fn dispatch_toggle(state: &Arc<AppState>, shared: &SharedState, is_mute: bool) {
    let mut writer_slot = lock(&shared.writer);
    let Some(writer) = writer_slot.as_mut() else {
        return;
    };

    let snapshot = {
        let mut voice = lock(&shared.voice);
        if !matches!(voice.connection, DiscordConnectionState::Connected) {
            return;
        }
        if is_mute {
            voice.muted = !voice.muted;
        } else {
            voice.deafened = !voice.deafened;
        }
        voice.clone()
    };

    let args = if is_mute {
        json!({ "mute": snapshot.muted })
    } else {
        json!({ "deaf": snapshot.deafened })
    };
    let nonce = next_nonce(shared);
    match build_request(CMD_SET_VOICE_SETTINGS, args, nonce) {
        Ok(payload) => {
            if let Err(error) = ipc::write_frame(writer, OP_FRAME, &payload) {
                eprintln!("[discord] error: failed to send voice settings: {error}");
            }
        }
        Err(error) => eprintln!("[discord] error: {error}"),
    }

    drop(writer_slot);
    state.publish_discord(
        snapshot.connection,
        snapshot.muted,
        snapshot.deafened,
        snapshot.channel,
    );
}

fn join_channel_args(channel_id: Option<String>) -> Value {
    match channel_id {
        Some(channel_id) => json!({ "channel_id": channel_id, "force": true }),
        None => json!({ "channel_id": Value::Null }),
    }
}

fn message_subscription_args(channel_id: &str) -> Value {
    json!({ "channel_id": channel_id })
}

fn presence_subscription_args(user_id: &str) -> Value {
    json!({ "user_id": user_id })
}

fn dispatch_join_channel(shared: &SharedState, channel_id: Option<String>) {
    if !is_connected(shared) {
        eprintln!("[discord] join dropped: not connected");
        return;
    }
    if let Err(error) = send_request(
        shared,
        CMD_SELECT_VOICE_CHANNEL,
        join_channel_args(channel_id),
    ) {
        eprintln!("[discord] error: SELECT_VOICE_CHANNEL failed: {error}");
    }
}

fn subscribe_message_channel(shared: &SharedState, channel_id: &str) {
    let mut set = lock(&shared.subscribed_message_channels);
    if set.contains(channel_id) {
        return;
    }
    let args = message_subscription_args(channel_id);
    let mut subscribed = true;
    for event in [EVT_MESSAGE_CREATE, EVT_MESSAGE_UPDATE, EVT_MESSAGE_DELETE] {
        if let Err(error) = send_event_request(
            shared,
            CMD_SUBSCRIBE,
            Some(event),
            args.clone(),
        ) {
            subscribed = false;
            eprintln!(
                "[discord] error: SUBSCRIBE {event} failed for channel {channel_id}: {error}"
            );
        }
    }
    if subscribed {
        set.insert(channel_id.to_string());
    }
}

fn unsubscribe_message_channel(shared: &SharedState, channel_id: &str) {
    let mut set = lock(&shared.subscribed_message_channels);
    if !set.remove(channel_id) {
        return;
    }
    let args = message_subscription_args(channel_id);
    for event in [EVT_MESSAGE_CREATE, EVT_MESSAGE_UPDATE, EVT_MESSAGE_DELETE] {
        if let Err(error) = send_event_request(
            shared,
            CMD_UNSUBSCRIBE,
            Some(event),
            args.clone(),
        ) {
            eprintln!(
                "[discord] error: UNSUBSCRIBE {event} failed for channel {channel_id}: {error}"
            );
        }
    }
}

/// Moves the single active voice subscription to `active_channel_id`. Only
/// sends UNSUBSCRIBE/SUBSCRIBE when the tracked channel actually changes
/// (redundant reconciles for the same channel are no-ops, so repeated
/// `VOICE_CHANNEL_SELECT` events cannot churn the subscription).
fn reconcile_voice_subscriptions(shared: &SharedState, active_channel_id: Option<&str>) {
    let transition = {
        let tracked = lock(&shared.subscribed_voice_channel_id);
        voice_subscription_transition(tracked.as_deref(), active_channel_id)
    };
    let Some((previous, next)) = transition else {
        return;
    };

    if let Some(previous) = previous {
        for event in VOICE_SUBSCRIPTION_EVENTS {
            let _ = send_event_request(
                shared,
                CMD_UNSUBSCRIBE,
                Some(event),
                voice_subscription_args(&previous),
            );
        }
    }

    let mut subscribed = next.clone();
    if let Some(next) = &next {
        for event in VOICE_SUBSCRIPTION_EVENTS {
            if let Err(error) = send_event_request(
                shared,
                CMD_SUBSCRIBE,
                Some(event),
                voice_subscription_args(next),
            ) {
                eprintln!(
                    "[discord] error: SUBSCRIBE {event} failed for voice channel {next}: {error}"
                );
                subscribed = None;
            }
        }
    }
    *lock(&shared.subscribed_voice_channel_id) = subscribed;
}

fn reconcile_message_subscriptions(
    shared: &SharedState,
    state: &Arc<AppState>,
    voice_channel_id: Option<&str>,
) {
    let mut desired = HashSet::new();
    if let Some(pinned) = state.pinned_chat_channel_id() {
        desired.insert(pinned);
    }
    if let Some(voice) = voice_channel_id.filter(|id| !id.is_empty()) {
        desired.insert(voice.to_string());
    }

    let previous = lock(&shared.subscribed_message_channels).clone();
    for channel_id in previous.difference(&desired) {
        unsubscribe_message_channel(shared, channel_id);
    }
    for channel_id in desired.difference(&previous) {
        subscribe_message_channel(shared, channel_id);
    }
}

fn dispatch_subscribe_channel(
    shared: &SharedState,
    state: &Arc<AppState>,
    channel_id: String,
    subscribe: bool,
) {
    if !is_connected(shared) {
        return;
    }
    if subscribe {
        subscribe_message_channel(shared, &channel_id);
    } else {
        unsubscribe_message_channel(shared, &channel_id);
    }

    let voice_channel_id = lock(&shared.voice)
        .channel
        .as_ref()
        .map(|channel| channel.id.clone());
    reconcile_message_subscriptions(shared, state, voice_channel_id.as_deref());
}

fn dispatch_send_message(state: &Arc<AppState>, request: SendMessageRequest) {
    let webhook_url = state.pinned_chat_webhook_url();
    let is_guild = state.channel_is_guild(&request.channel_id);
    let result = if let Some(webhook_url) = webhook_url.filter(|_| is_guild) {
        let (username, avatar_url) = state.current_user_identity();
        let adapter = WebhookMessageAdapter {
            webhook_url,
            username,
            avatar_url,
        };
        let _ = adapter.capability();
        let _ = adapter.route();
        adapter.send(&request)
    } else {
        match state.bot_token() {
            Some(bot_token) => {
                let adapter = RestMessageAdapter { bot_token };
                let _ = adapter.capability();
                let _ = adapter.route();
                adapter.send(&request)
            }
            None => Err(MessageSendError {
                code: MessageSendErrorCode::NotConfigured,
                message: crate::contract::BOT_TOKEN_MISSING_MESSAGE.to_string(),
                http_status: None,
                retry_after_ms: None,
            }),
        }
    };
    match result {
        Ok(sent) => state.apply_send_success(&request, sent),
        Err(error) => state.apply_send_failure(&request.channel_id, &request.nonce, error),
    }
}

fn dispatch_request_reauth(app: &AppHandle, shared: &SharedState) {
    auth::clear_token(app);
    // Ask the client to close the current session so the worker reconnects and
    // runs the OAuth AUTHORIZE flow again with the new scopes.
    let mut slot = lock(&shared.writer);
    if let Some(writer) = slot.as_mut() {
        let _ = ipc::write_frame(writer, OP_CLOSE, &json!({}));
    }
    *slot = None;
}

fn dispatch_sync_guild_channels(shared: &SharedState, guild_id: String) {
    if !is_connected(shared) {
        return;
    }
    if let Err(error) = send_request_with_pending(
        shared,
        CMD_GET_CHANNELS,
        json!({ "guild_id": guild_id }),
        PendingFetch::GuildChannels {
            guild_id: guild_id.clone(),
            guild_name: None,
        },
    ) {
        eprintln!("[discord] error: GET_CHANNELS failed to send for {guild_id}: {error}");
    }
}

fn dispatch_refresh_channels(shared: &SharedState, channel_ids: Vec<String>) {
    if !is_connected(shared) {
        return;
    }
    for channel_id in channel_ids {
        let pending = PendingFetch::ChannelMeta {
            channel_id: channel_id.clone(),
        };
        if let Err(error) = send_request_with_pending(
            shared,
            CMD_GET_CHANNEL,
            json!({ "channel_id": channel_id.clone() }),
            pending,
        ) {
            eprintln!("[discord] error: GET_CHANNEL refresh failed to send for {channel_id}: {error}");
            break;
        }
    }
}

fn spawn_dispatcher(
    app: AppHandle,
    state: Arc<AppState>,
    rx: Receiver<DiscordRequest>,
    shared: Arc<SharedState>,
    stop: Arc<AtomicBool>,
) {
    let result = thread::Builder::new()
        .name("discord-ipc-dispatcher".to_string())
        .spawn(move || {
            while let Ok(request) = rx.recv() {
                match request {
                    DiscordRequest::ToggleMute => dispatch_toggle(&state, &shared, true),
                    DiscordRequest::ToggleDeafen => dispatch_toggle(&state, &shared, false),
                    DiscordRequest::JoinChannel { channel_id } => {
                        dispatch_join_channel(&shared, Some(channel_id))
                    }
                    DiscordRequest::LeaveVoiceChannel => dispatch_join_channel(&shared, None),
                    DiscordRequest::RefreshChannels { channel_ids } => {
                        dispatch_refresh_channels(&shared, channel_ids)
                    }
                    DiscordRequest::SyncGuildChannels { guild_id } => {
                        dispatch_sync_guild_channels(&shared, guild_id)
                    }
                    DiscordRequest::SendMessage(request) => {
                        dispatch_send_message(&state, request)
                    }
                    DiscordRequest::SubscribeChannel { channel_id } => {
                        dispatch_subscribe_channel(&shared, &state, channel_id, true)
                    }
                    DiscordRequest::UnsubscribeChannel { channel_id } => {
                        dispatch_subscribe_channel(&shared, &state, channel_id, false)
                    }
                    DiscordRequest::RequestReauth => {
                        dispatch_request_reauth(&app, &shared);
                    }
                    DiscordRequest::Shutdown => {
                        stop.store(true, Ordering::SeqCst);
                        let mut slot = lock(&shared.writer);
                        *slot = None;
                        drop(slot);
                        lock(&shared.pending).clear();
                        break;
                    }
                }
            }
        });
    if let Err(error) = result {
        eprintln!("[discord] error: failed to spawn dispatcher thread: {error}");
    }
}

fn run_worker(
    app: AppHandle,
    state: Arc<AppState>,
    shared: Arc<SharedState>,
    stop: Arc<AtomicBool>,
) {
    let Some(creds) = load_credentials() else {
        publish_disconnected(
            &state,
            &shared,
            "DISCORD_CLIENT_ID is not configured".to_string(),
        );
        return;
    };

    let mut backoff = RECONNECT_BASE_MS;
    let mut attempt: u32 = 1;

    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }

        publish_voice(&state, &shared, |voice| {
            voice.connection = DiscordConnectionState::Connecting { attempt };
        });

        let (mut stream, index) = match ipc::connect() {
            Ok(pair) => pair,
            Err(error) => {
                eprintln!("[discord] error: failed to connect to Discord IPC: {error}");
                publish_disconnected(
                    &state,
                    &shared,
                    "Discord client not running".to_string(),
                );
                if sleep_backoff(&stop, &mut backoff) {
                    return;
                }
                attempt = attempt.saturating_add(1);
                continue;
            }
        };
        eprintln!("[discord] connected to pipe {index}");
        lock(&shared.pending).clear();

        match establish_session(&app, &state, &shared, &creds, &mut stream) {
            Ok(seed) => {
                let writer = match stream.try_clone() {
                    Ok(writer) => writer,
                    Err(error) => {
                        eprintln!(
                            "[discord] error: failed to clone Discord stream: {error}"
                        );
                        publish_disconnected(
                            &state,
                            &shared,
                            format!("failed to clone Discord stream: {error}"),
                        );
                        if sleep_backoff(&stop, &mut backoff) {
                            return;
                        }
                        attempt = attempt.saturating_add(1);
                        continue;
                    }
                };

                // The writer clone keeps the short RPC write timeout; the
                // reader blocks indefinitely while the session is alive.
                if let Err(error) = stream.set_timeout(None) {
                    eprintln!("[discord] error: failed to clear read timeout: {error}");
                }

                {
                    let mut slot = lock(&shared.writer);
                    *slot = Some(writer);
                }

                state.set_message_stream_state(
                    seed.message_stream_available,
                    seed.scopes.clone(),
                    seed.stream_unavailable_reason.clone(),
                );
                publish_voice(&state, &shared, |voice| {
                    voice.connection = DiscordConnectionState::Connected;
                    voice.muted = seed.muted;
                    voice.deafened = seed.deafened;
                    voice.channel = seed.channel.clone();
                });
                // Seed the roster from the GET_CHANNEL response and subscribe
                // once to the active channel's voice events.
                state.set_voice_participants(seed.participants.clone());
                reconcile_voice_subscriptions(
                    &shared,
                    seed.channel.as_ref().map(|channel| channel.id.as_str()),
                );

                if seed.message_stream_available {
                    reconcile_message_subscriptions(
                        &shared,
                        &state,
                        seed.channel.as_ref().map(|channel| channel.id.as_str()),
                    );
                }
                if let Some(channel) = seed.channel.clone() {
                    let saved = SavedVoiceChannel {
                        id: channel.id,
                        name: channel.name,
                        guild_id: channel.guild_id.clone(),
                        guild_name: seed.guild_name.clone(),
                    };
                    state.record_joined_channel(saved, seed.member_count);
                    if let Some(guild_id) = channel.guild_id.filter(|id| !id.is_empty()) {
                        if let Err(error) = send_request_with_pending(
                            &shared,
                            CMD_GET_CHANNELS,
                            json!({ "guild_id": guild_id }),
                            PendingFetch::GuildChannels {
                                guild_id: guild_id.clone(),
                                guild_name: seed.guild_name.clone(),
                            },
                        ) {
                            eprintln!(
                                "[discord] error: GET_CHANNELS failed to send for {guild_id}: {error}"
                            );
                        }
                    }
                }
                eprintln!("[discord] ready");

                backoff = RECONNECT_BASE_MS;
                attempt = 1;

                let reason = reader_loop(&state, &shared, &mut stream);
                eprintln!("[discord] error: reader loop exited: {reason}");

                {
                    let mut slot = lock(&shared.writer);
                    *slot = None;
                }
                lock(&shared.pending).clear();

                if stop.load(Ordering::SeqCst) {
                    return;
                }

                publish_disconnected(&state, &shared, reason);
                if sleep_backoff(&stop, &mut backoff) {
                    return;
                }
            }
            Err(SessionEnd::Fatal(message)) => {
                eprintln!("[discord] error: {message}");
                {
                    let mut slot = lock(&shared.writer);
                    *slot = None;
                }
                state.set_message_stream_state(false, Vec::new(), Some("discordDisconnected".to_string()));
                publish_disconnected(&state, &shared, message);
                return;
            }
            Err(SessionEnd::Transient(message)) => {
                eprintln!("[discord] error: {message}");
                {
                    let mut slot = lock(&shared.writer);
                    *slot = None;
                }
                state.set_message_stream_state(false, Vec::new(), Some("discordDisconnected".to_string()));
                publish_disconnected(&state, &shared, message);
                if sleep_backoff(&stop, &mut backoff) {
                    return;
                }
                attempt = attempt.saturating_add(1);
            }
        }
    }
}

pub fn spawn(
    app: AppHandle,
    state: Arc<AppState>,
    rx: Receiver<DiscordRequest>,
) {
    let shared = SharedState::new();
    let stop = Arc::new(AtomicBool::new(false));

    spawn_dispatcher(app.clone(), state.clone(), rx, shared.clone(), stop.clone());

    let result = thread::Builder::new()
        .name("discord-ipc-worker".to_string())
        .spawn(move || run_worker(app, state, shared, stop));
    if let Err(error) = result {
        eprintln!("[discord] error: failed to spawn Discord IPC worker thread: {error}");
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_guild_channels_accepts_wrapped_object_shape() {
        let payload = json!({
            "channels": [
                {"id": "c2", "name": "raid", "type": 2, "position": 2},
                {"id": "t1", "name": "text", "type": 0, "position": 0},
                {"id": "c1", "name": "lobby", "type": 2, "position": 1}
            ]
        });
        let parsed = parse_guild_channels(&payload).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].id, "c1");
        assert_eq!(parsed[0].name, "lobby");
        assert_eq!(parsed[1].id, "c2");
        assert_eq!(parsed[1].position, 2);
    }

    #[test]
    fn parse_guild_channels_accepts_legacy_bare_array() {
        let payload = json!([
            {"id": "c1", "name": "lobby", "type": 2, "position": 0}
        ]);
        let parsed = parse_guild_channels(&payload).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "c1");
    }

    #[test]
    fn parse_guild_channels_rejects_invalid_payloads() {
        assert!(parse_guild_channels(&json!({"channels": "nope"})).is_none());
        assert!(parse_guild_channels(&json!({})).is_none());
        assert!(parse_guild_channels(&json!(null)).is_none());
    }

    #[test]
    fn parse_guild_channels_filters_and_sorts_by_position() {
        let payload = json!({"channels": [
            {"id": "b", "name": "beta", "type": 2, "position": 5},
            {"id": "a", "name": "alpha", "type": 2, "position": 1},
            {"id": "t", "name": "text", "type": 0, "position": 0},
            {"id": "bad", "name": "no-type", "position": 2}
        ]});
        let parsed = parse_guild_channels(&payload).unwrap();
        let ids: Vec<&str> = parsed.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b"]);
    }

    #[test]
    fn join_channel_request_serializes_channel_id_and_force() {
        assert_eq!(
            join_channel_args(Some("123".to_string())),
            json!({ "channel_id": "123", "force": true })
        );
        assert_eq!(
            join_channel_args(None),
            json!({ "channel_id": null })
        );
    }

    #[test]
    fn message_subscription_args_include_channel_id() {
        assert_eq!(
            message_subscription_args("456"),
            json!({ "channel_id": "456" })
        );
    }

    #[test]
    fn voice_participant_parses_avatar_streaming_and_speaking_defaults() {
        let value = json!({
            "user": {
                "id": "42",
                "username": "alice",
                "global_name": "Alice",
                "avatar": "a_avatar"
            },
            "voice_state": { "self_stream": true }
        });
        let participant = voice_participant_from_value(&value).unwrap();
        assert_eq!(participant.user_id, "42");
        assert_eq!(participant.display_name, "Alice");
        assert_eq!(
            participant.avatar_url.as_deref(),
            Some("https://cdn.discordapp.com/avatars/42/a_avatar.gif?size=64")
        );
        assert!(participant.streaming);
        assert!(!participant.speaking);
    }

    #[test]
    fn presence_subscription_args_include_authenticated_user_id() {
        assert_eq!(
            presence_subscription_args("789"),
            json!({ "user_id": "789" })
        );
    }

    #[test]
    fn voice_subscription_transition_only_moves_on_change() {
        assert_eq!(voice_subscription_transition(None, None), None);
        assert_eq!(
            voice_subscription_transition(Some("111"), Some("111")),
            None,
            "repeated VOICE_CHANNEL_SELECT for the active channel must not resubscribe"
        );
        assert_eq!(
            voice_subscription_transition(None, Some("111")),
            Some((None, Some("111".to_string())))
        );
        assert_eq!(
            voice_subscription_transition(Some("111"), Some("222")),
            Some((Some("111".to_string()), Some("222".to_string())))
        );
        assert_eq!(
            voice_subscription_transition(Some("111"), None),
            Some((Some("111".to_string()), None))
        );
    }

    #[test]
    fn reconnect_resets_voice_subscription_tracking() {
        let shared = SharedState::new();
        *lock(&shared.subscribed_voice_channel_id) = Some("111".to_string());
        assert_eq!(
            lock(&shared.subscribed_voice_channel_id).as_deref(),
            Some("111")
        );

        // New RPC session: subscriptions died with the old pipe, so the same
        // active channel must be subscribed again.
        reset_voice_subscription(&shared);
        let tracked = lock(&shared.subscribed_voice_channel_id).clone();
        assert!(tracked.is_none());
        assert_eq!(
            voice_subscription_transition(tracked.as_deref(), Some("111")),
            Some((None, Some("111".to_string())))
        );
    }

    #[test]
    fn voice_state_updates_for_other_channels_are_ignored() {
        let active = Some("111");
        assert!(voice_state_belongs_to_channel(
            &json!({ "channel_id": "111", "user": { "id": "1" } }),
            active
        ));
        assert!(!voice_state_belongs_to_channel(
            &json!({ "channel_id": "222", "user": { "id": "1" } }),
            active
        ));
        // Explicit null channel_id means the user left; never merge it.
        assert!(!voice_state_belongs_to_channel(
            &json!({ "channel_id": null, "user": { "id": "1" } }),
            active
        ));
        // Payload without channel info is accepted only while in voice.
        assert!(voice_state_belongs_to_channel(
            &json!({ "user": { "id": "1" } }),
            active
        ));
        assert!(!voice_state_belongs_to_channel(
            &json!({ "user": { "id": "1" } }),
            None
        ));
        assert!(!voice_state_belongs_to_channel(
            &json!({ "channel_id": "111" }),
            None
        ));
    }

    fn voice_channel_frame(entries: Value) -> Value {
        json!({
            "id": "111",
            "name": "lounge",
            "type": 2,
            "guild_id": "900",
            "voice_states": entries
        })
    }

    #[test]
    fn voice_participants_survive_voice_state_update_and_reconnect_seed() {
        let state = crate::state::test_app_state(crate::config::AppConfig::default());

        // Initial GET_CHANNEL seed.
        let frame = voice_channel_frame(json!([
            {
                "channel_id": "111",
                "self_stream": false,
                "user": { "id": "1", "username": "alice" }
            },
            {
                "channel_id": "111",
                "self_stream": false,
                "user": { "id": "2", "username": "bob" }
            }
        ]));
        let participants = voice_channel_participants(&frame);
        assert_eq!(participants.len(), 2);
        state.set_voice_participants(participants);
        state.update_voice_speaking("1", true);

        // VOICE_STATE_UPDATE for mute/deafen/self_stream must merge only that
        // participant and preserve the SPEAKING_* driven flag.
        let update = json!({
            "channel_id": "111",
            "self_stream": true,
            "user": { "id": "1", "username": "alice" }
        });
        assert!(voice_state_belongs_to_channel(&update, Some("111")));
        let parsed = voice_participant_from_value(&update).expect("update parses");
        assert!(!parsed.speaking, "voice state frames carry no speaking flag");
        state.upsert_voice_participant_preserving_speaking(parsed);

        let snapshot = state.snapshot();
        assert_eq!(snapshot.voice_participants.len(), 2);
        assert_eq!(snapshot.voice_member_count, 2);
        let alice = snapshot
            .voice_participants
            .iter()
            .find(|participant| participant.user_id == "1")
            .expect("alice stays in roster");
        assert!(alice.speaking, "speaking flag preserved across state update");
        assert!(alice.streaming, "self_stream update applied");
        assert!(snapshot
            .voice_participants
            .iter()
            .any(|participant| participant.user_id == "2"));

        // A VOICE_STATE_UPDATE from another channel cannot wipe/alter the roster.
        let other = json!({
            "channel_id": "222",
            "self_stream": false,
            "user": { "id": "1", "username": "alice" }
        });
        assert!(!voice_state_belongs_to_channel(&other, Some("111")));

        // Reconnect: the new session refetches GET_CHANNEL and re-seeds the
        // same roster; the list never vanishes.
        let reseed = voice_channel_frame(json!([
            {
                "channel_id": "111",
                "self_stream": true,
                "user": { "id": "1", "username": "alice" }
            },
            {
                "channel_id": "111",
                "self_stream": false,
                "user": { "id": "2", "username": "bob" }
            },
            {
                "channel_id": "111",
                "self_stream": false,
                "user": { "id": "3", "username": "carol" }
            }
        ]));
        state.set_voice_participants(voice_channel_participants(&reseed));
        let snapshot = state.snapshot();
        assert_eq!(snapshot.voice_member_count, 3);
        assert_eq!(snapshot.voice_participants.len(), 3);
    }

    #[test]
    fn speaking_start_on_loaded_participants_marks_only_that_user() {
        let frame = voice_channel_frame(json!([
            { "channel_id": "111", "user": { "id": "1", "username": "alice" } },
            { "channel_id": "111", "user": { "id": "2", "username": "bob" } }
        ]));
        let mut participants = voice_channel_participants(&frame);
        assert!(mark_speaking_in_participants(&mut participants, "2"));
        assert!(participants
            .iter()
            .find(|participant| participant.user_id == "2")
            .map(|participant| participant.speaking)
            .unwrap_or(false));
        assert!(!participants
            .iter()
            .find(|participant| participant.user_id == "1")
            .map(|participant| participant.speaking)
            .unwrap_or(true));
        assert!(!mark_speaking_in_participants(&mut participants, "999"));
        assert_eq!(participants.len(), 2);
    }
}
