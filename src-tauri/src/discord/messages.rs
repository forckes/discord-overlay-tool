use std::collections::{HashMap, VecDeque};

use serde_json::Value;

use crate::contract::{
    ChatMessage, MediaAttachment, MediaKind, MessageBadges, MINI_CHAT_VISIBLE_MESSAGES,
    MESSAGE_STORE_CAP_PER_CHANNEL,
};

fn value_to_string(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn non_empty_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(value_to_string)
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

/// Collapses all whitespace runs into single spaces and truncates to 140 chars
/// with a trailing `…`.
pub fn single_line(content: &str) -> String {
    let collapsed = content.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > 140 {
        let mut truncated: String = collapsed.chars().take(139).collect();
        truncated.push('…');
        truncated
    } else {
        collapsed
    }
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parses an ISO-8601 UTC-ish timestamp (`2024-01-02T03:04:05.678Z`) to Unix ms.
pub fn parse_timestamp_ms(timestamp: &str) -> Option<u64> {
    let timestamp = timestamp.trim();
    let (date_part, time_and_offset) = timestamp.split_once('T').or_else(|| timestamp.split_once('t'))?;

    let mut date_parts = date_part.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: u32 = date_parts.next()?.parse().ok()?;
    let day: u32 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let (time_part, offset_seconds) = if let Some(stripped) = time_and_offset.strip_suffix('Z') {
        (stripped, 0i64)
    } else if let Some(stripped) = time_and_offset.strip_suffix('z') {
        (stripped, 0i64)
    } else if let Some(index) = time_and_offset.rfind(['+', '-']) {
        let (time, offset) = time_and_offset.split_at(index);
        let sign = if offset.starts_with('-') { -1i64 } else { 1i64 };
        let offset = &offset[1..];
        let (offset_hours, offset_minutes) = offset.split_once(':')?;
        let offset_hours: i64 = offset_hours.parse().ok()?;
        let offset_minutes: i64 = offset_minutes.parse().ok()?;
        (
            time,
            sign * (offset_hours * 3600 + offset_minutes * 60),
        )
    } else {
        (time_and_offset, 0i64)
    };

    let (hms, fraction) = match time_part.split_once('.') {
        Some((hms, fraction)) => (hms, Some(fraction)),
        None => (time_part, None),
    };
    let mut time_parts = hms.split(':');
    let hour: i64 = time_parts.next()?.parse().ok()?;
    let minute: i64 = time_parts.next()?.parse().ok()?;
    let second: i64 = time_parts.next()?.parse().ok()?;
    if time_parts.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }

    let millis = match fraction {
        Some(fraction) => {
            let digits: String = fraction.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                0
            } else {
                let mut padded = digits.chars().take(3).collect::<String>();
                while padded.len() < 3 {
                    padded.push('0');
                }
                padded.parse::<u64>().ok()?
            }
        }
        None => 0,
    };

    let days = days_from_civil(year, month, day);
    let total_seconds = days
        .checked_mul(86_400)?
        .checked_add(hour * 3600)?
        .checked_add(minute * 60)?
        .checked_add(second)?
        .checked_sub(offset_seconds)?;
    if total_seconds < 0 {
        return None;
    }
    u64::try_from(total_seconds)
        .ok()?
        .checked_mul(1000)?
        .checked_add(millis)
}

fn parse_attachment(value: &Value, index: usize) -> Option<MediaAttachment> {
    let id = non_empty_string(value.get("id")).unwrap_or_else(|| format!("attachment-{index}"));
    let url = value
        .get("proxy_url")
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
        .or_else(|| {
            value
                .get("url")
                .and_then(Value::as_str)
                .filter(|url| !url.is_empty())
        })?
        .to_string();
    let proxy_url = value
        .get("proxy_url")
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
        .map(str::to_string);
    let content_type = value
        .get("content_type")
        .and_then(Value::as_str)
        .map(|content_type| content_type.to_ascii_lowercase())
        .filter(|content_type| !content_type.is_empty());
    let filename = value
        .get("filename")
        .and_then(Value::as_str)
        .filter(|filename| !filename.is_empty())
        .map(str::to_string);

    let url_without_query = url.split(['?', '#']).next().unwrap_or(url.as_str());
    let lower_url = url_without_query.to_ascii_lowercase();
    let lower_filename = filename
        .as_deref()
        .map(|name| name.to_ascii_lowercase())
        .unwrap_or_default();
    let content_type_ref = content_type.as_deref().unwrap_or("");

    let is_gif = content_type_ref.starts_with("image/gif")
        || lower_filename.ends_with(".gif")
        || lower_url.ends_with(".gif");

    let kind = if is_gif {
        MediaKind::Gif
    } else if content_type_ref.starts_with("image/") {
        MediaKind::Image
    } else if content_type_ref.starts_with("video/") {
        MediaKind::Video
    } else if content_type_ref.is_empty() {
        if [".png", ".jpg", ".jpeg", ".webp"]
            .iter()
            .any(|ext| lower_filename.ends_with(ext) || lower_url.ends_with(ext))
        {
            MediaKind::Image
        } else if [".mp4", ".mov", ".webm", ".mkv"]
            .iter()
            .any(|ext| lower_filename.ends_with(ext) || lower_url.ends_with(ext))
        {
            MediaKind::Video
        } else {
            MediaKind::File
        }
    } else {
        MediaKind::File
    };

    let thumbnail_url = match kind {
        MediaKind::Image | MediaKind::Gif => proxy_url,
        _ => None,
    };

    let width = value
        .get("width")
        .and_then(Value::as_u64)
        .and_then(|width| u32::try_from(width).ok());
    let height = value
        .get("height")
        .and_then(Value::as_u64)
        .and_then(|height| u32::try_from(height).ok());
    let size_bytes = value.get("size").and_then(Value::as_u64).unwrap_or(0);

    Some(MediaAttachment {
        id,
        kind,
        url,
        thumbnail_url,
        width,
        height,
        content_type,
        size_bytes,
        filename,
    })
}

fn author_avatar_url(author_id: &str, author: Option<&Value>) -> Option<String> {
    let author = author?;
    if let Some(url) = author
        .get("avatar_url")
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
    {
        return Some(url.to_string());
    }
    if author_id.is_empty() {
        return None;
    }
    if let Some(avatar) = author
        .get("avatar")
        .and_then(Value::as_str)
        .filter(|avatar| !avatar.is_empty())
    {
        let extension = if avatar.starts_with("a_") { "gif" } else { "png" };
        return Some(format!(
            "https://cdn.discordapp.com/avatars/{author_id}/{avatar}.{extension}?size=64"
        ))
    }
    let discriminator = author
        .get("discriminator")
        .and_then(value_to_string)
        .unwrap_or_else(|| "0".to_string());
    let index = if let Ok(number) = discriminator.parse::<u32>() {
        number % 5
    } else {
        let mut acc = 0u32;
        for byte in author_id.as_bytes() {
            acc = acc.wrapping_mul(31).wrapping_add(*byte as u32);
        }
        acc % 5
    };
    Some(format!(
        "https://cdn.discordapp.com/embed/avatars/{index}.png"
    ))
}

fn message_mentions_user(message: &Value, content: &str, user_id: &str) -> bool {
    if user_id.is_empty() {
        return false;
    }
    if content.contains(&format!("<@{user_id}>")) || content.contains(&format!("<@!{user_id}>")) {
        return true;
    }
    message
        .get("mentions")
        .and_then(Value::as_array)
        .map(|mentions| {
            mentions.iter().any(|mention| {
                mention
                    .get("id")
                    .and_then(value_to_string)
                    .as_deref()
                    == Some(user_id)
            })
        })
        .unwrap_or(false)
}

/// Parses a `MESSAGE_CREATE` frame payload (`frame.data`) or a bare message
/// object into a `ChatMessage`.
pub fn parse_message(raw: &Value, current_user_id: Option<&str>) -> Option<ChatMessage> {
    let (message, frame_channel_id) = match raw.get("message") {
        Some(message) if message.is_object() => (
            message,
            raw.get("channel_id").and_then(value_to_string),
        ),
        _ => (raw, raw.get("channel_id").and_then(value_to_string)),
    };

    let id = non_empty_string(message.get("id"))?;
    let channel_id = non_empty_string(message.get("channel_id"))
        .or(frame_channel_id)
        .filter(|channel_id| !channel_id.is_empty())?;
    let guild_id = non_empty_string(message.get("guild_id"));
    let author = message.get("author");
    let author_id = non_empty_string(author.and_then(|author| author.get("id")))
        .unwrap_or_default();
    let author_name = non_empty_string(author.and_then(|author| author.get("username")))
        .or_else(|| non_empty_string(author.and_then(|author| author.get("global_name"))))
        .unwrap_or_else(|| "Unknown".to_string());
    let author_avatar_url = author_avatar_url(&author_id, author);

    let timestamp_ms = message
        .get("timestamp")
        .and_then(Value::as_str)
        .and_then(parse_timestamp_ms)
        .unwrap_or(0);
    let content = message
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut media = Vec::new();
    let mut badges = MessageBadges::default();
    if let Some(attachments) = message.get("attachments").and_then(Value::as_array) {
        for (index, attachment) in attachments.iter().enumerate() {
            if let Some(parsed) = parse_attachment(attachment, index) {
                match parsed.kind {
                    MediaKind::Gif => badges.has_gif = true,
                    MediaKind::Image => badges.has_image = true,
                    MediaKind::Video | MediaKind::File => {}
                }
                media.push(parsed);
            }
        }
    }

    if let Some(embeds) = message.get("embeds").and_then(Value::as_array) {
        for (embed_index, embed) in embeds.iter().enumerate() {
            let mut candidate_objects: Vec<&Value> = Vec::new();
            for key in ["video", "thumbnail", "image"] {
                if let Some(value) = embed.get(key) {
                    candidate_objects.push(value);
                }
            }
            for (candidate_index, candidate) in candidate_objects.into_iter().enumerate() {
                let url = candidate
                    .get("proxy_url")
                    .and_then(Value::as_str)
                    .or_else(|| candidate.get("url").and_then(Value::as_str));
                let Some(url) = url.filter(|url| !url.is_empty()) else {
                    continue;
                };
                let lower = url.to_ascii_lowercase();
                let kind = if lower.contains(".gif")
                    || lower.contains("tenor")
                    || lower.contains("giphy")
                {
                    MediaKind::Gif
                } else if lower.contains(".mp4")
                    || lower.contains(".webm")
                {
                    MediaKind::Video
                } else if [".png", ".jpg", ".jpeg", ".webp"]
                    .iter()
                    .any(|ext| lower.contains(ext))
                {
                    MediaKind::Image
                } else {
                    continue;
                };
                match kind {
                    MediaKind::Gif => badges.has_gif = true,
                    MediaKind::Image => badges.has_image = true,
                    _ => {}
                }
                media.push(MediaAttachment {
                    id: format!("embed-{embed_index}-{candidate_index}"),
                    kind,
                    url: url.to_string(),
                    thumbnail_url: candidate
                        .get("proxy_url")
                        .and_then(Value::as_str)
                        .or(Some(url))
                        .map(str::to_string),
                    width: candidate
                        .get("width")
                        .and_then(Value::as_u64)
                        .and_then(|width| u32::try_from(width).ok()),
                    height: candidate
                        .get("height")
                        .and_then(Value::as_u64)
                        .and_then(|height| u32::try_from(height).ok()),
                    content_type: None,
                    size_bytes: 0,
                    filename: None,
                });
            }
        }
    }

    // Direct image/GIF links in message content are also rendered as media.
    for (index, token) in content.split_whitespace().enumerate() {
        let lower = token.to_ascii_lowercase();
        if !(lower.contains(".gif")
            || lower.contains(".png")
            || lower.contains(".jpg")
            || lower.contains(".jpeg")
            || lower.contains(".webp"))
        {
            continue;
        }
        let url = token.trim_matches(|ch: char| matches!(ch, '<' | '>' | ')' | '(' | ',' | ';'));
        if url.is_empty() {
            continue;
        }
        let kind = if lower.contains(".gif")
            || lower.contains("tenor")
            || lower.contains("giphy")
        {
            MediaKind::Gif
        } else {
            MediaKind::Image
        };
        if media.iter().any(|item| item.url == url) {
            continue;
        }
        match kind {
            MediaKind::Gif => badges.has_gif = true,
            MediaKind::Image => badges.has_image = true,
            _ => {}
        }
        media.push(MediaAttachment {
            id: format!("content-{index}"),
            kind,
            url: url.to_string(),
            thumbnail_url: Some(url.to_string()),
            width: None,
            height: None,
            content_type: None,
            size_bytes: 0,
            filename: None,
        });
    }

    let current_user_id = current_user_id.filter(|id| !id.is_empty());
    let is_own = current_user_id
        .map(|user_id| !author_id.is_empty() && author_id == user_id)
        .unwrap_or(false);
    let mentions_me = current_user_id
        .map(|user_id| message_mentions_user(message, &content, user_id))
        .unwrap_or(false);

    Some(ChatMessage {
        id,
        channel_id,
        guild_id: guild_id.clone(),
        author_id,
        author_name,
        author_avatar_url,
        timestamp_ms,
        single_line: single_line(&content),
        content,
        media,
        badges,
        mentions_me,
        is_dm: guild_id.is_none(),
        is_own,
        pending: false,
        failed: false,
    })
}

/// Per-channel ring buffer of recent messages (oldest → newest).
#[derive(Debug, Default, Clone)]
pub struct MessageStore {
    channels: HashMap<String, VecDeque<ChatMessage>>,
}

impl MessageStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn channel_messages(&self, channel_id: &str) -> Option<&VecDeque<ChatMessage>> {
        self.channels.get(channel_id)
    }

    pub fn push_message(&mut self, message: ChatMessage) -> bool {
        let channel_id = message.channel_id.clone();
        let entry = self.channels.entry(channel_id).or_default();
        if let Some(existing) = entry.iter_mut().find(|existing| existing.id == message.id) {
            if *existing == message {
                return false;
            }
            *existing = message;
            return true;
        }
        entry.push_back(message);
        while entry.len() > MESSAGE_STORE_CAP_PER_CHANNEL {
            entry.pop_front();
        }
        true
    }

    /// Replaces the optimistic `pending:{nonce}` message with the acked one, or
    /// appends the acked message when the optimistic entry is gone.
    pub fn upsert_by_nonce(
        &mut self,
        channel_id: &str,
        nonce: &str,
        message: ChatMessage,
    ) -> bool {
        let temp_id = format!("pending:{nonce}");
        let entry = self.channels.entry(channel_id.to_string()).or_default();
        if let Some(existing) = entry.iter_mut().find(|existing| existing.id == temp_id) {
            *existing = message;
            return true;
        }
        entry.push_back(message);
        while entry.len() > MESSAGE_STORE_CAP_PER_CHANNEL {
            entry.pop_front();
        }
        false
    }

    pub fn mark_failed_by_nonce(&mut self, channel_id: &str, nonce: &str) -> Option<ChatMessage> {
        let temp_id = format!("pending:{nonce}");
        let entry = self.channels.get_mut(channel_id)?;
        let existing = entry.iter_mut().find(|existing| existing.id == temp_id)?;
        existing.pending = false;
        existing.failed = true;
        Some(existing.clone())
    }

    pub fn apply_update(&mut self, message: ChatMessage) -> bool {
        if let Some(entry) = self.channels.get_mut(&message.channel_id) {
            if let Some(existing) = entry.iter_mut().find(|existing| existing.id == message.id) {
                *existing = message;
                return true;
            }
        }
        for entry in self.channels.values_mut() {
            if let Some(existing) = entry.iter_mut().find(|existing| existing.id == message.id) {
                *existing = message;
                return true;
            }
        }
        false
    }

    pub fn apply_delete(&mut self, channel_id: Option<&str>, message_id: &str) -> bool {
        match channel_id {
            Some(channel_id) => {
                let Some(entry) = self.channels.get_mut(channel_id) else {
                    return false;
                };
                let before = entry.len();
                entry.retain(|message| message.id != message_id);
                entry.len() != before
            }
            None => {
                let mut removed = false;
                for entry in self.channels.values_mut() {
                    let before = entry.len();
                    entry.retain(|message| message.id != message_id);
                    removed |= entry.len() != before;
                }
                removed
            }
        }
    }

    pub fn last_n(&self, channel_id: &str, n: usize) -> Vec<ChatMessage> {
        let n = n.min(MINI_CHAT_VISIBLE_MESSAGES);
        if n == 0 {
            return Vec::new();
        }
        let Some(entry) = self.channels.get(channel_id) else {
            return Vec::new();
        };
        let skip = entry.len().saturating_sub(n);
        entry.iter().skip(skip).cloned().collect()
    }

    pub fn find_author(&self, channel_id: &str, message_id: &str) -> Option<String> {
        self.channels
            .get(channel_id)?
            .iter()
            .find(|message| message.id == message_id)
            .map(|message| message.author_id.clone())
    }

    pub fn find_by_id(&self, channel_id: &str, message_id: &str) -> Option<ChatMessage> {
        self.channels
            .get(channel_id)?
            .iter()
            .find(|message| message.id == message_id)
            .cloned()
    }

    pub fn find_by_nonce(&self, channel_id: &str, nonce: &str) -> Option<ChatMessage> {
        let temp_id = format!("pending:{nonce}");
        self.find_by_id(channel_id, &temp_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::MediaKind;
    use serde_json::json;

    fn raw_message(content: &str, attachments: Value) -> Value {
        json!({
            "id": "m1",
            "channel_id": "c1",
            "guild_id": "g1",
            "author": {
                "id": "u1",
                "username": "alice",
                "avatar": "abc"
            },
            "timestamp": "2024-01-02T03:04:05.678Z",
            "content": content,
            "attachments": attachments
        })
    }

    #[test]
    fn parses_wrapped_and_bare_message_shapes() {
        let bare = raw_message("hello", json!([]));
        let parsed = parse_message(&bare, Some("u2")).unwrap();
        assert_eq!(parsed.id, "m1");
        assert_eq!(parsed.channel_id, "c1");
        assert_eq!(parsed.guild_id.as_deref(), Some("g1"));
        assert_eq!(parsed.author_id, "u1");
        assert_eq!(parsed.author_name, "alice");
        assert_eq!(
            parsed.author_avatar_url.as_deref(),
            Some("https://cdn.discordapp.com/avatars/u1/abc.png?size=64")
        );
        assert_eq!(parsed.timestamp_ms, 1_704_164_645_678);
        assert_eq!(parsed.content, "hello");
        assert!(!parsed.is_own);
        assert!(!parsed.is_dm);
        assert!(!parsed.mentions_me);

        let wrapped = json!({
            "channel_id": "c1",
            "message": bare.clone()
        });
        let parsed = parse_message(&wrapped, Some("u1")).unwrap();
        assert_eq!(parsed.id, "m1");
        assert!(parsed.is_own);

        let frame_fallback = json!({
            "channel_id": "frame-channel",
            "message": {
                "id": "m2",
                "author": {"id": "u9", "username": "bob"},
                "content": "hi <@u2>",
                "timestamp": "2024-01-02T03:04:05.000Z"
            }
        });
        let parsed = parse_message(&frame_fallback, Some("u2")).unwrap();
        assert_eq!(parsed.channel_id, "frame-channel");
        assert!(parsed.is_dm);
        assert!(parsed.mentions_me);
    }

    #[test]
    fn parses_iso_timestamps_with_offsets_and_fractions() {
        assert_eq!(
            parse_timestamp_ms("1970-01-01T00:00:00Z"),
            Some(0)
        );
        assert_eq!(
            parse_timestamp_ms("1970-01-01T00:00:01.5Z"),
            Some(1500)
        );
        assert_eq!(
            parse_timestamp_ms("2024-01-02T05:04:05+02:00"),
            Some(1_704_164_645_000)
        );
        assert_eq!(parse_timestamp_ms("not-a-timestamp"), None);
    }

    #[test]
    fn attachment_classification_and_thumbnails() {
        let attachments = json!([
            {"id": "a1", "url": "https://cdn/x.png", "proxy_url": "https://media/x.png", "content_type": "image/png", "width": 100, "height": 50, "size": 123, "filename": "x.png"},
            {"id": "a2", "url": "https://cdn/y.gif", "proxy_url": "https://media/y.gif", "content_type": "image/gif", "size": 10, "filename": "y.gif"},
            {"id": "a3", "url": "https://cdn/z.mp4", "content_type": "video/mp4", "size": 99, "filename": "z.mp4"},
            {"id": "a4", "url": "https://cdn/doc.pdf", "content_type": "application/pdf", "size": 5, "filename": "doc.pdf"},
            {"id": "a5", "url": "https://cdn/photo.jpg", "content_type": "image/jpeg", "proxy_url": "https://media/photo.jpg", "size": 7, "filename": "photo.jpg"}
        ]);
        let parsed = parse_message(&raw_message("files", attachments), None).unwrap();
        assert_eq!(parsed.media.len(), 5);
        assert_eq!(parsed.media[0].kind, MediaKind::Image);
        assert_eq!(parsed.media[0].thumbnail_url.as_deref(), Some("https://media/x.png"));
        assert_eq!(parsed.media[0].width, Some(100));
        assert_eq!(parsed.media[0].height, Some(50));
        assert_eq!(parsed.media[0].size_bytes, 123);
        assert_eq!(parsed.media[1].kind, MediaKind::Gif);
        assert_eq!(parsed.media[1].thumbnail_url.as_deref(), Some("https://media/y.gif"));
        assert_eq!(parsed.media[2].kind, MediaKind::Video);
        assert!(parsed.media[2].thumbnail_url.is_none());
        assert_eq!(parsed.media[3].kind, MediaKind::File);
        assert!(parsed.media[3].thumbnail_url.is_none());
        assert_eq!(parsed.media[4].kind, MediaKind::Image);
        assert!(parsed.badges.has_image);
        assert!(parsed.badges.has_gif);
    }

    #[test]
    fn embeds_and_direct_links_extract_gif_and_image_media() {
        let raw = json!({
            "id": "membed",
            "channel_id": "c1",
            "guild_id": "g1",
            "author": { "id": "u1", "username": "alice", "avatar": null },
            "timestamp": "2024-01-02T03:04:05.678Z",
            "content": "look https://media.giphy.com/media/test/giphy.gif",
            "embeds": [{
                "type": "rich",
                "thumbnail": { "url": "https://tenor.com/view/test.gif", "proxy_url": "https://media.tenor.com/test.gif" },
                "image": { "url": "https://cdn.discordapp.com/example.png" }
            }]
        });
        let parsed = parse_message(&raw, None).unwrap();
        assert!(parsed.media.iter().any(|item| item.kind == MediaKind::Gif && item.url.contains("tenor")));
        assert!(parsed.media.iter().any(|item| item.kind == MediaKind::Image && item.url.contains("example.png")));
        assert!(parsed.media.iter().any(|item| item.kind == MediaKind::Gif && item.url.contains("giphy.gif")));
        assert!(parsed.badges.has_gif);
        assert!(parsed.badges.has_image);
    }

    #[test]
    fn ring_buffer_replacement_keeps_fixed_last_four() {
        let mut store = MessageStore::new();
        for index in 0..6 {
            store.push_message(message(&format!("m{index}"), "pinned", "x"));
        }
        let last = store.last_n("pinned", 4);
        assert_eq!(
            last.iter().map(|message| message.id.as_str()).collect::<Vec<_>>(),
            vec!["m2", "m3", "m4", "m5"]
        );
    }

    #[test]
    fn single_line_collapses_whitespace_and_truncates_to_140_chars() {
        assert_eq!(single_line("  hello\n\t world  "), "hello world");
        let long = "a".repeat(200);
        let truncated = single_line(&long);
        assert_eq!(truncated.chars().count(), 140);
        assert!(truncated.ends_with('…'));
    }

    fn message(id: &str, channel_id: &str, content: &str) -> ChatMessage {
        ChatMessage {
            id: id.to_string(),
            channel_id: channel_id.to_string(),
            guild_id: Some("g1".to_string()),
            author_id: "u1".to_string(),
            author_name: "alice".to_string(),
            author_avatar_url: None,
            timestamp_ms: 0,
            content: content.to_string(),
            single_line: content.to_string(),
            media: Vec::new(),
            badges: MessageBadges::default(),
            mentions_me: false,
            is_dm: false,
            is_own: false,
            pending: false,
            failed: false,
        }
    }

    #[test]
    fn store_caps_per_channel_and_returns_last_four_oldest_to_newest() {
        let mut store = MessageStore::new();
        for index in 0..(MESSAGE_STORE_CAP_PER_CHANNEL + 5) {
            store.push_message(message(&format!("m{index}"), "c1", "x"));
        }
        let all = store.channel_messages("c1").unwrap();
        assert_eq!(all.len(), MESSAGE_STORE_CAP_PER_CHANNEL);
        assert_eq!(all.front().unwrap().id, "m5");
        assert_eq!(all.back().unwrap().id, "m54");

        let last = store.last_n("c1", 4);
        let ids: Vec<&str> = last.iter().map(|msg| msg.id.as_str()).collect();
        assert_eq!(ids, vec!["m51", "m52", "m53", "m54"]);
    }

    #[test]
    fn store_update_delete_and_nonce_upsert() {
        let mut store = MessageStore::new();
        store.push_message(message("pending:abc", "c1", "optimistic"));
        let mut acked = message("m100", "c1", "optimistic");
        acked.pending = false;
        assert!(store.upsert_by_nonce("c1", "abc", acked));
        let messages = store.last_n("c1", 4);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].id, "m100");

        let mut updated = messages[0].clone();
        updated.content = "edited".to_string();
        updated.single_line = "edited".to_string();
        assert!(store.apply_update(updated));
        assert_eq!(store.last_n("c1", 4)[0].content, "edited");

        assert!(store.apply_delete(Some("c1"), "m100"));
        assert!(!store.apply_delete(Some("c1"), "m100"));
        assert!(store.last_n("c1", 4).is_empty());

        store.push_message(message("pending:fail", "c2", "oops"));
        let failed = store.mark_failed_by_nonce("c2", "fail").unwrap();
        assert!(failed.failed);
        assert!(!failed.pending);
    }
}
