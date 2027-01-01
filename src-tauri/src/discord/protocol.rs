use serde::{Deserialize, Serialize};

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;
pub const MAX_FRAME_BYTES: usize = 1 << 20;

pub const CMD_AUTHORIZE: &str = "AUTHORIZE";
pub const CMD_AUTHENTICATE: &str = "AUTHENTICATE";
pub const CMD_SUBSCRIBE: &str = "SUBSCRIBE";
pub const CMD_GET_VOICE_SETTINGS: &str = "GET_VOICE_SETTINGS";
pub const CMD_GET_SELECTED_VOICE_CHANNEL: &str = "GET_SELECTED_VOICE_CHANNEL";
pub const CMD_SET_VOICE_SETTINGS: &str = "SET_VOICE_SETTINGS";
pub const CMD_GET_CHANNEL: &str = "GET_CHANNEL";
pub const CMD_GET_CHANNELS: &str = "GET_CHANNELS";
pub const CMD_GET_GUILD: &str = "GET_GUILD";
pub const CMD_SELECT_VOICE_CHANNEL: &str = "SELECT_VOICE_CHANNEL";
pub const CMD_UNSUBSCRIBE: &str = "UNSUBSCRIBE";

pub const EVT_READY: &str = "READY";
pub const EVT_VOICE_SETTINGS_UPDATE: &str = "VOICE_SETTINGS_UPDATE";
pub const EVT_VOICE_CHANNEL_SELECT: &str = "VOICE_CHANNEL_SELECT";
pub const EVT_VOICE_STATE_CREATE: &str = "VOICE_STATE_CREATE";
pub const EVT_VOICE_STATE_UPDATE: &str = "VOICE_STATE_UPDATE";
pub const EVT_VOICE_STATE_DELETE: &str = "VOICE_STATE_DELETE";
pub const EVT_SPEAKING_START: &str = "SPEAKING_START";
pub const EVT_SPEAKING_STOP: &str = "SPEAKING_STOP";
pub const EVT_MESSAGE_CREATE: &str = "MESSAGE_CREATE";
pub const EVT_MESSAGE_UPDATE: &str = "MESSAGE_UPDATE";
pub const EVT_MESSAGE_DELETE: &str = "MESSAGE_DELETE";
/// Discord RPC self-presence event name.
pub const EVT_PRESENCE_UPDATE: &str = "PRESENCE_UPDATE";

pub const RPC_SCOPES: [&str; 4] = ["rpc", "rpc.voice.read", "rpc.voice.write", "messages.read"];

pub const SCOPE_MESSAGES_READ: &str = "messages.read";

/// Returns true when the granted scopes allow subscribing to message events.
pub fn has_message_read_scope(scopes: &[String]) -> bool {
    scopes.iter().any(|scope| scope == SCOPE_MESSAGES_READ)
}

#[derive(Debug, Serialize)]
pub struct HandshakePayload<'a> {
    pub v: u32,
    pub client_id: &'a str,
}

#[derive(Debug, Serialize)]
pub struct RpcRequest<'a> {
    pub cmd: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evt: Option<&'a str>,
    pub args: serde_json::Value,
    pub nonce: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct RpcFrame {
    #[serde(default)]
    #[allow(dead_code)]
    pub cmd: Option<String>,
    #[serde(default)]
    pub evt: Option<String>,
    #[serde(default)]
    pub nonce: Option<String>,
    #[serde(default)]
    pub data: serde_json::Value,
    #[serde(default)]
    pub code: Option<i64>,
    #[serde(default)]
    pub message: Option<String>,
}
