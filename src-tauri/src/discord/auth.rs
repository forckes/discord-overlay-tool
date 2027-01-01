use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::env::{redirect_uri, DiscordCredentials};

const TOKEN_URL: &str = "https://discord.com/api/v10/oauth2/token";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedToken {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_ms: u64,
    #[serde(default)]
    pub scopes: Vec<String>,
}

#[derive(Debug)]
pub enum TokenExchangeError {
    MissingClientSecret,
    Http(String),
    Discord(String),
}

impl fmt::Display for TokenExchangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TokenExchangeError::MissingClientSecret => {
                write!(f, "DISCORD_CLIENT_SECRET is not configured")
            }
            TokenExchangeError::Http(message) => write!(f, "HTTP error: {message}"),
            TokenExchangeError::Discord(message) => write!(f, "Discord OAuth error: {message}"),
        }
    }
}

fn token_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|dir| dir.join("discord-token.json"))
}

pub fn load_token(app: &AppHandle) -> Option<CachedToken> {
    let path = token_path(app)?;
    let bytes = fs::read(&path).ok()?;
    match serde_json::from_slice::<CachedToken>(&bytes) {
        Ok(token) => Some(token),
        Err(error) => {
            eprintln!("[discord] invalid cached token {}: {error}", path.display());
            None
        }
    }
}

pub fn save_token(app: &AppHandle, token: &CachedToken) -> Result<(), String> {
    let path = token_path(app).ok_or_else(|| "app data directory is unavailable".to_string())?;
    let parent = path
        .parent()
        .ok_or_else(|| "token path has no parent directory".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
    let bytes = serde_json::to_vec_pretty(token)
        .map_err(|error| format!("failed to serialize token: {error}"))?;
    fs::write(&path, bytes).map_err(|error| format!("failed to write {}: {error}", path.display()))
}

pub fn clear_token(app: &AppHandle) {
    if let Some(path) = token_path(app) {
        if let Err(error) = fs::remove_file(&path) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!("[discord] failed to remove {}: {error}", path.display());
            }
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn parse_token_response(value: &serde_json::Value) -> Result<CachedToken, TokenExchangeError> {
    let access_token = value
        .get("access_token")
        .and_then(serde_json::Value::as_str)
        .filter(|token| !token.is_empty())
        .ok_or_else(|| TokenExchangeError::Discord("missing access_token in response".to_string()))?
        .to_string();

    let refresh_token = value
        .get("refresh_token")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);

    let expires_at_ms = value
        .get("expires_in")
        .and_then(serde_json::Value::as_u64)
        .map(|seconds| now_ms().saturating_add(seconds.saturating_mul(1000)))
        .unwrap_or(0);

    let scopes = value
        .get("scope")
        .and_then(serde_json::Value::as_str)
        .map(|scope| {
            scope
                .split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Ok(CachedToken {
        access_token,
        refresh_token,
        expires_at_ms,
        scopes,
    })
}

fn request_token(form: Vec<(&str, &str)>) -> Result<CachedToken, TokenExchangeError> {
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .new_agent();

    let response = agent
        .post(TOKEN_URL)
        .send_form(form)
        .map_err(|error| TokenExchangeError::Http(error.to_string()))?;

    let status = response.status();
    let mut response = response;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|error| TokenExchangeError::Http(error.to_string()))?;

    let value: serde_json::Value = serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);

    if !status.is_success() {
        let error = value
            .get("error")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("oauth_failed");
        let description = value
            .get("error_description")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let message = if description.is_empty() {
            format!("{error} ({})", status.as_u16())
        } else {
            format!("{error} ({}): {description}", status.as_u16())
        };
        return Err(TokenExchangeError::Discord(message));
    }

    parse_token_response(&value)
}

pub fn exchange_code(
    creds: &DiscordCredentials,
    code: &str,
) -> Result<CachedToken, TokenExchangeError> {
    let secret = creds
        .client_secret
        .as_deref()
        .ok_or(TokenExchangeError::MissingClientSecret)?;

    let redirect_uri = redirect_uri();
    request_token(vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("client_id", creds.client_id.as_str()),
        ("client_secret", secret),
        ("redirect_uri", redirect_uri.as_str()),
    ])
}

pub fn refresh_token(
    creds: &DiscordCredentials,
    refresh: &str,
) -> Result<CachedToken, TokenExchangeError> {
    let secret = creds
        .client_secret
        .as_deref()
        .ok_or(TokenExchangeError::MissingClientSecret)?;

    request_token(vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh),
        ("client_id", creds.client_id.as_str()),
        ("client_secret", secret),
    ])
}
