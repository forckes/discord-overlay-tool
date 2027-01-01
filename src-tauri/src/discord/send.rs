use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::contract::{
    MessageSendError, MessageSendErrorCode, SendCapability, SendRoute, TOAST_MAX_CONTENT_CHARS,
};

const DISCORD_API_BASE: &str = "https://discord.com/api/v10";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendMessageRequest {
    pub channel_id: String,
    pub content: String,
    pub nonce: String,
    pub reply_to: Option<String>,
    pub mention_reply_author: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentMessage {
    pub id: String,
    pub channel_id: String,
    pub timestamp_ms: u64,
}

pub trait MessageSendAdapter: Send + Sync {
    fn route(&self) -> SendRoute;
    fn capability(&self) -> SendCapability;
    fn send(&self, request: &SendMessageRequest) -> Result<SentMessage, MessageSendError>;
}

fn error(
    code: MessageSendErrorCode,
    message: impl Into<String>,
    http_status: Option<u16>,
    retry_after_ms: Option<u64>,
) -> MessageSendError {
    MessageSendError {
        code,
        message: message.into(),
        http_status,
        retry_after_ms,
    }
}

pub fn validate_content(content: &str) -> Result<String, MessageSendError> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err(error(
            MessageSendErrorCode::EmptyContent,
            "Message content is empty",
            None,
            None,
        ));
    }
    if trimmed.chars().count() > TOAST_MAX_CONTENT_CHARS {
        return Err(error(
            MessageSendErrorCode::ContentTooLong,
            format!("Message exceeds {TOAST_MAX_CONTENT_CHARS} characters"),
            None,
            None,
        ));
    }
    Ok(trimmed.to_string())
}

fn parse_retry_after(value: &Value, header: Option<&str>) -> Option<u64> {
    let from_body = value
        .get("retry_after")
        .and_then(Value::as_f64)
        .map(|seconds| (seconds * 1000.0).round() as u64);
    from_body.or_else(|| {
        header.and_then(|header| header.trim().parse::<f64>().ok())
            .map(|seconds| (seconds * 1000.0).round() as u64)
    })
}

fn error_message(value: &Value, fallback: &str) -> String {
    value
        .get("message")
        .and_then(Value::as_str)
        .filter(|message| !message.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| fallback.to_string())
}

fn map_rest_status(
    status: u16,
    body: &Value,
    retry_after_header: Option<&str>,
) -> MessageSendError {
    match status {
        401 => error(
            MessageSendErrorCode::Unauthorized,
            "Discord rejected the bot token; check DISCORD_BOT_TOKEN or Settings",
            Some(status),
            None,
        ),
        403 => error(
            MessageSendErrorCode::MissingScope,
            "Discord bot lacks permission to send messages in this channel (grant View Channel + Send Messages, or configure a webhook URL for guild channels)",
            Some(status),
            None,
        ),
        404 => error(
            MessageSendErrorCode::ChannelNotFound,
            "Channel not found",
            Some(status),
            None,
        ),
        429 => error(
            MessageSendErrorCode::RateLimited,
            error_message(body, "Rate limited by Discord"),
            Some(status),
            parse_retry_after(body, retry_after_header),
        ),
        _ => error(
            MessageSendErrorCode::DiscordError,
            error_message(body, &format!("Discord returned HTTP {status}")),
            Some(status),
            None,
        ),
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .new_agent()
}

fn parse_sent(channel_id: &str, body: &Value) -> Result<SentMessage, MessageSendError> {
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| {
            error(
                MessageSendErrorCode::DiscordError,
                "Discord response did not include a message id",
                None,
                None,
            )
        })?
        .to_string();
    let timestamp_ms = body
        .get("timestamp")
        .and_then(Value::as_str)
        .and_then(super::messages::parse_timestamp_ms)
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_millis() as u64)
                .unwrap_or(0)
        });
    Ok(SentMessage {
        id,
        channel_id: body
            .get("channel_id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .unwrap_or(channel_id)
            .to_string(),
        timestamp_ms,
    })
}

/// Sends via the Discord REST API using the configured bot token.
pub struct RestMessageAdapter {
    pub bot_token: String,
}

impl RestMessageAdapter {
    pub fn authorization_header(&self) -> String {
        format!("Bot {}", self.bot_token)
    }
}

impl MessageSendAdapter for RestMessageAdapter {
    fn route(&self) -> SendRoute {
        SendRoute::Rest
    }

    fn capability(&self) -> SendCapability {
        SendCapability::Ready
    }

    fn send(&self, request: &SendMessageRequest) -> Result<SentMessage, MessageSendError> {
        let url = format!(
            "{DISCORD_API_BASE}/channels/{}/messages",
            request.channel_id
        );
        let mut body = json!({
            "content": request.content,
            "nonce": request.nonce,
            "enforce_nonce": true,
        });
        if let Some(reply_to) = request
            .reply_to
            .as_deref()
            .filter(|id| !id.is_empty())
        {
            body["message_reference"] = json!({
                "message_id": reply_to,
                "fail_if_not_exists": false,
            });
        }
        if let Some(author_id) = request
            .mention_reply_author
            .as_deref()
            .filter(|id| !id.is_empty())
        {
            // Only include the mention when it fits inside the 2000 char cap.
            let mention = format!("<@{author_id}> ");
            if request.content.chars().count() + mention.chars().count()
                <= TOAST_MAX_CONTENT_CHARS
            {
                body["content"] = json!(format!("{mention}{}", request.content));
                body["allowed_mentions"] = json!({ "users": [author_id] });
            }
        }

        let response = agent()
            .post(&url)
            .header("Authorization", self.authorization_header())
            .header("Content-Type", "application/json")
            .send_json(&body)
            .map_err(|err| {
                error(
                    MessageSendErrorCode::Network,
                    format!("Network error while sending message: {err}"),
                    None,
                    None,
                )
            })?;

        let status = response.status().as_u16();
        let retry_after_header = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let mut response = response;
        let text = response.body_mut().read_to_string().unwrap_or_default();
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);

        if status == 200 || status == 201 {
            return parse_sent(&request.channel_id, &value);
        }
        if status >= 400 {
            return Err(map_rest_status(
                status,
                &value,
                retry_after_header.as_deref(),
            ));
        }
        parse_sent(&request.channel_id, &value)
    }
}

/// Sends via a Discord webhook URL (guild channels only).
pub struct WebhookMessageAdapter {
    pub webhook_url: String,
    pub username: Option<String>,
    pub avatar_url: Option<String>,
}

impl MessageSendAdapter for WebhookMessageAdapter {
    fn route(&self) -> SendRoute {
        SendRoute::Webhook
    }

    fn capability(&self) -> SendCapability {
        SendCapability::Ready
    }

    fn send(&self, request: &SendMessageRequest) -> Result<SentMessage, MessageSendError> {
        let separator = if self.webhook_url.contains('?') { '&' } else { '?' };
        let url = format!("{}{separator}wait=true", self.webhook_url);
        let mut body = json!({ "content": request.content });
        if let Some(username) = self.username.as_deref().filter(|name| !name.is_empty()) {
            body["username"] = json!(username);
        }
        if let Some(avatar_url) = self.avatar_url.as_deref().filter(|url| !url.is_empty()) {
            body["avatar_url"] = json!(avatar_url);
        }
        if let Some(author_id) = request
            .mention_reply_author
            .as_deref()
            .filter(|id| !id.is_empty())
        {
            let mention = format!("<@{author_id}> ");
            if request.content.chars().count() + mention.chars().count()
                <= TOAST_MAX_CONTENT_CHARS
            {
                body["content"] = json!(format!("{mention}{}", request.content));
                body["allowed_mentions"] = json!({ "users": [author_id] });
            }
        }

        let response = agent()
            .post(&url)
            .header("Content-Type", "application/json")
            .send_json(&body)
            .map_err(|err| {
                error(
                    MessageSendErrorCode::Network,
                    format!("Network error while sending webhook message: {err}"),
                    None,
                    None,
                )
            })?;

        let status = response.status().as_u16();
        let retry_after_header = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let mut response = response;
        let text = response.body_mut().read_to_string().unwrap_or_default();
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);

        if status == 200 || status == 201 {
            let sent = parse_sent(&request.channel_id, &value);
            return sent;
        }
        Err(map_rest_status(
            status,
            &value,
            retry_after_header.as_deref(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_empty_and_overlong_content() {
        assert_eq!(
            validate_content("   ").unwrap_err().code,
            MessageSendErrorCode::EmptyContent
        );
        let too_long = "a".repeat(TOAST_MAX_CONTENT_CHARS + 1);
        assert_eq!(
            validate_content(&too_long).unwrap_err().code,
            MessageSendErrorCode::ContentTooLong
        );
        assert_eq!(validate_content("  hi  ").unwrap(), "hi");
    }

    #[test]
    fn authorization_header_is_bot_prefixed() {
        let adapter = RestMessageAdapter {
            bot_token: "abc".to_string(),
        };
        assert_eq!(adapter.authorization_header(), "Bot abc");
    }

    #[test]
    fn maps_rest_status_to_send_error_codes() {
        let unauthorized = map_rest_status(401, &Value::Null, None);
        assert_eq!(unauthorized.code, MessageSendErrorCode::Unauthorized);
        assert_eq!(
            unauthorized.message,
            "Discord rejected the bot token; check DISCORD_BOT_TOKEN or Settings"
        );
        let forbidden = map_rest_status(403, &Value::Null, None);
        assert_eq!(forbidden.code, MessageSendErrorCode::MissingScope);
        assert_eq!(
            forbidden.message,
            "Discord bot lacks permission to send messages in this channel (grant View Channel + Send Messages, or configure a webhook URL for guild channels)"
        );
        assert_eq!(
            map_rest_status(404, &Value::Null, None).code,
            MessageSendErrorCode::ChannelNotFound
        );
        let limited = map_rest_status(429, &json!({"message":"slow","retry_after":1.5}), None);
        assert_eq!(limited.code, MessageSendErrorCode::RateLimited);
        assert_eq!(limited.retry_after_ms, Some(1500));
        assert_eq!(
            map_rest_status(500, &json!({"message":"boom"}), None).code,
            MessageSendErrorCode::DiscordError
        );
    }
}
