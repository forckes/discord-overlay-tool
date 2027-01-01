use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tauri::AppHandle;

use crate::channels::DiscordChannelInfo;
use crate::config::SavedVoiceChannel;
use crate::contract::{DiscordChannel, DiscordConnectionState};
use crate::state::AppState;

use super::auth::{self, TokenExchangeError};
use super::env::{load_credentials, DiscordCredentials};
use super::ipc::{self, IpcStream};
use super::protocol::{
    HandshakePayload, RpcFrame, RpcRequest, CMD_AUTHENTICATE, CMD_AUTHORIZE, CMD_GET_CHANNEL,
    CMD_GET_CHANNELS, CMD_GET_GUILD, CMD_GET_SELECTED_VOICE_CHANNEL, CMD_GET_VOICE_SETTINGS,
    CMD_SELECT_VOICE_CHANNEL, CMD_SET_VOICE_SETTINGS, CMD_SUBSCRIBE, EVT_READY,
    EVT_VOICE_CHANNEL_SELECT, EVT_VOICE_SETTINGS_UPDATE, OP_CLOSE, OP_FRAME, OP_HANDSHAKE,
    OP_PING, OP_PONG, RPC_SCOPES,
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
    nonces: AtomicU64,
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
            nonces: AtomicU64::new(1),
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
    let nonce = next_nonce(shared);
    let payload = build_request(cmd, args, nonce)?;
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

/// Parses a `GET_CHANNELS` response: keeps voice channels (`type == 2`), sorts
/// by `position` ascending (stable, so ties keep Discord's returned order).
fn parse_guild_channels(data: &Value) -> Option<Vec<DiscordChannelInfo>> {
    let array = data.as_array()?;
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
) -> Result<(), RequestError> {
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
                    return Ok(());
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
    do_handshake(stream, creds).map_err(|error| map_request_error(error, creds))?;
    eprintln!("[discord] handshake ok");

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
            let _ = token.scopes.len();
            eprintln!("[discord] authenticating");
            let frame = rpc_call_sync(
                stream,
                shared,
                CMD_AUTHENTICATE,
                json!({ "access_token": token.access_token }),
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

        eprintln!("[discord] authenticating");
        let frame = rpc_call_sync(
            stream,
            shared,
            CMD_AUTHENTICATE,
            json!({ "access_token": token.access_token }),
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
                publish_voice(state, shared, |voice| voice.channel = Some(channel));
                return Ok(());
            }
            let Some(channel) = parse_channel(&frame.data) else {
                eprintln!(
                    "[discord] error: GET_CHANNEL returned an invalid channel for {channel_id}"
                );
                let channel = fallback_channel_for(state, &channel_id);
                publish_voice(state, shared, |voice| voice.channel = Some(channel));
                return Ok(());
            };
            let member_count = voice_state_count(&frame.data);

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
                    publish_voice(state, shared, |voice| voice.channel = Some(channel));
                    state.record_joined_channel(saved, member_count);
                    return Err(format!("Discord connection lost: {error}"));
                }
            } else {
                let saved = SavedVoiceChannel {
                    id: channel.id.clone(),
                    name: channel.name.clone(),
                    guild_id: None,
                    guild_name: None,
                };
                publish_voice(state, shared, |voice| voice.channel = Some(channel));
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

            let channel = DiscordChannel {
                id: channel_id.clone(),
                name: name.clone(),
                guild_id: Some(guild_id.clone()),
            };
            publish_voice(state, shared, |voice| voice.channel = Some(channel));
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
                    "[discord] error: GET_CHANNELS returned a non-array for {guild_id}"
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

                            // A new selection supersedes any in-flight selection
                            // fetches while leaving member-count refreshes intact.
                            {
                                let mut pending = lock(&shared.pending);
                                pending.retain(|_, entry| {
                                    matches!(entry, PendingFetch::ChannelMeta { .. })
                                });
                            }

                            if channel_id.is_empty() {
                                publish_voice(state, shared, |voice| voice.channel = None);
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

fn dispatch_join_channel(shared: &SharedState, channel_id: Option<String>) {
    if !is_connected(shared) {
        eprintln!("[discord] join dropped: not connected");
        return;
    }
    if let Err(error) = send_request(
        shared,
        CMD_SELECT_VOICE_CHANNEL,
        json!({ "channel_id": channel_id }),
    ) {
        eprintln!("[discord] error: SELECT_VOICE_CHANNEL failed: {error}");
    }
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

                publish_voice(&state, &shared, |voice| {
                    voice.connection = DiscordConnectionState::Connected;
                    voice.muted = seed.muted;
                    voice.deafened = seed.deafened;
                    voice.channel = seed.channel.clone();
                });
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
                publish_disconnected(&state, &shared, message);
                return;
            }
            Err(SessionEnd::Transient(message)) => {
                eprintln!("[discord] error: {message}");
                {
                    let mut slot = lock(&shared.writer);
                    *slot = None;
                }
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

    spawn_dispatcher(state.clone(), rx, shared.clone(), stop.clone());

    let result = thread::Builder::new()
        .name("discord-ipc-worker".to_string())
        .spawn(move || run_worker(app, state, shared, stop));
    if let Err(error) = result {
        eprintln!("[discord] error: failed to spawn Discord IPC worker thread: {error}");
    }
}

