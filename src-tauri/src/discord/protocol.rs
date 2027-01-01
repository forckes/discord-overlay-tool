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

pub const EVT_READY: &str = "READY";
pub const EVT_VOICE_SETTINGS_UPDATE: &str = "VOICE_SETTINGS_UPDATE";
pub const EVT_VOICE_CHANNEL_SELECT: &str = "VOICE_CHANNEL_SELECT";

pub const RPC_SCOPES: [&str; 3] = ["rpc", "rpc.voice.read", "rpc.voice.write"];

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
