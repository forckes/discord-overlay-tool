use std::collections::{HashMap, HashSet};

use crate::config::{
    GuildChannelConfig, SavedVoiceChannel, MAX_GUILD_ORDERED_CHANNELS, MAX_HIDDEN_CHANNELS,
    MAX_SAVED_CHANNELS,
};
use crate::contract::ChannelSlot;

/// Minimal voice-channel record parsed from a Discord `GET_CHANNELS` response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscordChannelInfo {
    pub id: String,
    pub name: String,
    pub position: i64,
}

/// Inserts a channel at the head of the auto-order history.
///
/// Any existing entry with the same id is removed first, the new entry goes to
/// index 0, and the list is truncated to `MAX_SAVED_CHANNELS`. Returns true
/// when the persisted list changed.
pub fn insert_auto(slots: &mut Vec<SavedVoiceChannel>, channel: SavedVoiceChannel) -> bool {
    let before = slots.clone();
    slots.retain(|slot| slot.id != channel.id);
    slots.insert(0, channel);
    slots.truncate(MAX_SAVED_CHANNELS);
    *slots != before
}

/// Manual-mode upsert: updates an existing entry in place without reordering,
/// or appends a new entry when there is room. When full, unknown channels are
/// ignored and the list is left untouched.
pub fn upsert_manual(slots: &mut Vec<SavedVoiceChannel>, channel: SavedVoiceChannel) -> bool {
    if let Some(existing) = slots.iter_mut().find(|slot| slot.id == channel.id) {
        if *existing == channel {
            false
        } else {
            *existing = channel;
            true
        }
    } else if slots.len() < MAX_SAVED_CHANNELS {
        slots.push(channel);
        true
    } else {
        false
    }
}

/// Swaps two slots. Out-of-bounds or identical indices are a no-op.
pub fn swap_slots(slots: &mut [SavedVoiceChannel], from: usize, to: usize) -> bool {
    if from == to || from >= slots.len() || to >= slots.len() {
        return false;
    }
    slots.swap(from, to);
    true
}

/// Clamps a slot index into `0..len` (or 0 for an empty list).
pub fn clamp_selection(index: u8, len: usize) -> u8 {
    if len == 0 {
        0
    } else {
        (index as usize).min(len - 1) as u8
    }
}

/// Moves a selection cursor by `delta` without wrapping, clamped to the slots.
pub fn step_selection(current: u8, delta: i8, len: usize) -> u8 {
    if len == 0 {
        return 0;
    }
    let next = current as i32 + delta as i32;
    next.clamp(0, len as i32 - 1) as u8
}

/// Drops empty ids, de-duplicates by id keeping the first occurrence, and
/// truncates to `MAX_SAVED_CHANNELS`.
pub fn normalize_channels(channels: Vec<SavedVoiceChannel>) -> Vec<SavedVoiceChannel> {
    let mut seen = HashSet::new();
    let mut normalized = Vec::with_capacity(channels.len().min(MAX_SAVED_CHANNELS));
    for channel in channels {
        if channel.id.is_empty() {
            continue;
        }
        if !seen.insert(channel.id.clone()) {
            continue;
        }
        normalized.push(channel);
        if normalized.len() >= MAX_SAVED_CHANNELS {
            break;
        }
    }
    normalized
}

/// Merges Discord's live voice-channel list into a stored profile.
///
/// - existing order is preserved verbatim;
/// - newly discovered ids append at the end in Discord's returned order;
/// - ids no longer returned by Discord are kept in order but moved to hidden
///   (so a temporarily-unreturned channel is restorable, never lost);
/// - names are refreshed for live ids and cached for absent ids.
///
/// Returns true when the profile changed.
pub fn merge_guild_channels(
    profile: &mut GuildChannelConfig,
    guild_name: Option<&str>,
    live: &[DiscordChannelInfo],
) -> bool {
    let before = profile.clone();

    if let Some(name) = guild_name.filter(|name| !name.is_empty()) {
        profile.guild_name = Some(name.to_string());
    }

    let live_ids: HashSet<&str> = live.iter().map(|channel| channel.id.as_str()).collect();
    let mut ordered: Vec<String> = profile
        .ordered_channel_ids
        .iter()
        .filter(|id| !id.is_empty())
        .cloned()
        .collect();

    // Preserve existing order, dedupe, then append newly discovered ids.
    let mut seen: HashSet<String> = HashSet::new();
    ordered.retain(|id| seen.insert(id.clone()));
    for channel in live {
        if channel.id.is_empty() || seen.contains(&channel.id) {
            continue;
        }
        if ordered.len() >= MAX_GUILD_ORDERED_CHANNELS {
            break;
        }
        seen.insert(channel.id.clone());
        ordered.push(channel.id.clone());
    }
    ordered.truncate(MAX_GUILD_ORDERED_CHANNELS);

    // Refresh the name cache; absent ids keep their cached names.
    let mut names = profile.channel_names.clone();
    for channel in live {
        if channel.id.is_empty() || channel.name.is_empty() {
            continue;
        }
        names.insert(channel.id.clone(), channel.name.clone());
    }
    let order_set: HashSet<&str> = ordered.iter().map(String::as_str).collect();
    names.retain(|id, _| order_set.contains(id.as_str()));

    // Absent ids become hidden; existing hidden ids that are still ordered stay.
    let mut hidden: Vec<String> = Vec::with_capacity(profile.hidden_channel_ids.len() + 4);
    let mut hidden_seen: HashSet<String> = HashSet::new();
    for id in &profile.hidden_channel_ids {
        if order_set.contains(id.as_str()) && hidden_seen.insert(id.clone()) {
            hidden.push(id.clone());
        }
    }
    for id in &ordered {
        if !live_ids.contains(id.as_str()) && hidden_seen.insert(id.clone()) {
            hidden.push(id.clone());
        }
    }
    hidden.truncate(MAX_HIDDEN_CHANNELS);

    profile.ordered_channel_ids = ordered;
    profile.hidden_channel_ids = hidden;
    profile.channel_names = names;

    *profile != before
}

fn slot_for_id(
    profile: &GuildChannelConfig,
    id: &str,
    guild_id: Option<&str>,
    member_counts: &HashMap<String, Option<u32>>,
) -> ChannelSlot {
    let name = profile
        .channel_names
        .get(id)
        .cloned()
        .unwrap_or_else(|| id.to_string());
    ChannelSlot {
        id: id.to_string(),
        name,
        guild_id: guild_id.map(str::to_string),
        guild_name: profile.guild_name.clone(),
        member_count: member_counts.get(id).copied().flatten(),
    }
}

/// Projects the visible slots for a guild profile: ordered minus hidden,
/// capped at 10 slots (keys 1-9, 0).
pub fn visible_slots(
    guild_id: Option<&str>,
    profile: &GuildChannelConfig,
    member_counts: &HashMap<String, Option<u32>>,
) -> Vec<ChannelSlot> {
    let hidden: HashSet<&str> = profile
        .hidden_channel_ids
        .iter()
        .map(String::as_str)
        .collect();
    profile
        .ordered_channel_ids
        .iter()
        .filter(|id| !id.is_empty() && !hidden.contains(id.as_str()))
        .take(MAX_SAVED_CHANNELS)
        .map(|id| slot_for_id(profile, id, guild_id, member_counts))
        .collect()
}

/// Projects the hidden slots for the hidden-channels restore sub-view.
pub fn hidden_slots(
    guild_id: Option<&str>,
    profile: &GuildChannelConfig,
    member_counts: &HashMap<String, Option<u32>>,
) -> Vec<ChannelSlot> {
    let ordered: HashSet<&str> = profile
        .ordered_channel_ids
        .iter()
        .map(String::as_str)
        .collect();
    profile
        .hidden_channel_ids
        .iter()
        .filter(|id| ordered.contains(id.as_str()))
        .map(|id| slot_for_id(profile, id, guild_id, member_counts))
        .collect()
}

/// Moves an item inside a slice from `from` to `to`, returning false when the
/// move is a no-op or out of bounds.
pub fn move_item<T>(items: &mut Vec<T>, from: usize, to: usize) -> bool {
    if from >= items.len() || to >= items.len() || from == to {
        return false;
    }
    let item = items.remove(from);
    items.insert(to, item);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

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
    fn insert_auto_moves_existing_to_front_and_caps_at_ten() {
        let mut slots = Vec::new();
        for index in 0..12 {
            assert!(insert_auto(
                &mut slots,
                saved(&index.to_string(), &index.to_string())
            ));
        }
        assert_eq!(slots.len(), MAX_SAVED_CHANNELS);
        assert_eq!(slots[0].id, "11");
        assert_eq!(slots[9].id, "2");

        // Re-inserting an existing id moves it to the front without duplicating.
        assert!(insert_auto(&mut slots, saved("5", "five")));
        assert_eq!(slots[0].id, "5");
        assert_eq!(slots[0].name, "five");
        assert_eq!(slots.iter().filter(|slot| slot.id == "5").count(), 1);
        assert_eq!(slots.len(), MAX_SAVED_CHANNELS);
    }

    #[test]
    fn upsert_manual_updates_in_place_and_appends_until_full() {
        let mut slots = vec![saved("a", "alpha"), saved("b", "beta")];
        assert!(!upsert_manual(&mut slots, saved("a", "alpha")));
        assert!(upsert_manual(&mut slots, saved("a", "alpha2")));
        assert_eq!(slots[0].name, "alpha2");
        assert_eq!(slots[1].id, "b");

        for index in 0..MAX_SAVED_CHANNELS {
            let id = format!("x{index}");
            upsert_manual(&mut slots, saved(&id, &id));
        }
        assert_eq!(slots.len(), MAX_SAVED_CHANNELS);

        // Full list ignores unknown ids.
        assert!(!upsert_manual(&mut slots, saved("overflow", "overflow")));
        assert_eq!(slots.len(), MAX_SAVED_CHANNELS);
        assert!(slots.iter().all(|slot| slot.id != "overflow"));
    }

    #[test]
    fn swap_clamp_and_step_helpers() {
        let mut slots = vec![saved("a", "a"), saved("b", "b"), saved("c", "c")];
        assert!(swap_slots(&mut slots, 0, 2));
        assert_eq!(slots[0].id, "c");
        assert_eq!(slots[2].id, "a");
        assert!(!swap_slots(&mut slots, 1, 1));
        assert!(!swap_slots(&mut slots, 0, 3));

        assert_eq!(clamp_selection(5, 0), 0);
        assert_eq!(clamp_selection(5, 3), 2);
        assert_eq!(step_selection(0, -1, 3), 0);
        assert_eq!(step_selection(2, 1, 3), 2);
        assert_eq!(step_selection(1, 1, 3), 2);
        assert_eq!(step_selection(0, 1, 0), 0);
    }

    #[test]
    fn normalize_channels_drops_empty_and_duplicates_and_truncates() {
        let mut input = vec![saved("", "empty"), saved("a", "a"), saved("a", "dup")];
        for index in 0..12 {
            let id = format!("id{index}");
            input.push(saved(&id, &id));
        }
        let normalized = normalize_channels(input);
        assert_eq!(normalized.len(), MAX_SAVED_CHANNELS);
        assert_eq!(normalized[0].id, "a");
        assert_eq!(normalized[0].name, "a");
        assert!(normalized.iter().all(|slot| !slot.id.is_empty()));
    }

    #[test]
    fn merge_preserves_order_appends_new_and_hides_absent() {
        let mut profile = GuildChannelConfig {
            guild_name: Some("My Server".to_string()),
            ordered_channel_ids: vec!["333".to_string(), "111".to_string()],
            hidden_channel_ids: vec![],
            channel_names: BTreeMap::new(),
            updated_at_ms: 0,
        };

        // 333 was user-ordered first; 111 exists; 222 is new; 333 still live.
        let changed = merge_guild_channels(
            &mut profile,
            Some("My Server"),
            &[info("111", "general", 0), info("333", "afk", 2), info("222", "raid-2", 1)],
        );
        assert!(changed);
        assert_eq!(
            profile.ordered_channel_ids,
            vec!["333".to_string(), "111".to_string(), "222".to_string()]
        );
        assert!(profile.hidden_channel_ids.is_empty());
        assert_eq!(profile.channel_names.get("222").map(String::as_str), Some("raid-2"));

        // Re-merging the same live list is a no-op.
        assert!(!merge_guild_channels(
            &mut profile,
            Some("My Server"),
            &[info("111", "general", 0), info("333", "afk", 2), info("222", "raid-2", 1)],
        ));

        // 111 disappears from Discord: kept in order, moved to hidden.
        let changed = merge_guild_channels(
            &mut profile,
            Some("My Server"),
            &[info("333", "afk", 2), info("222", "raid-2", 1)],
        );
        assert!(changed);
        assert_eq!(
            profile.ordered_channel_ids,
            vec!["333".to_string(), "111".to_string(), "222".to_string()]
        );
        assert_eq!(profile.hidden_channel_ids, vec!["111".to_string()]);
        // Name cache survives absence (offline render).
        assert_eq!(profile.channel_names.get("111").map(String::as_str), Some("general"));
    }

    #[test]
    fn merge_keeps_user_hidden_when_channel_is_live_again() {
        let mut profile = GuildChannelConfig {
            guild_name: None,
            ordered_channel_ids: vec!["111".to_string(), "222".to_string()],
            hidden_channel_ids: vec!["222".to_string()],
            channel_names: BTreeMap::new(),
            updated_at_ms: 0,
        };
        assert!(merge_guild_channels(
            &mut profile,
            Some("Server"),
            &[info("111", "general", 0), info("222", "afk", 1)],
        ));
        assert_eq!(profile.hidden_channel_ids, vec!["222".to_string()]);
        assert_eq!(profile.guild_name.as_deref(), Some("Server"));

        let counts = HashMap::new();
        let visible = visible_slots(Some("g"), &profile, &counts);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, "111");
        let hidden = hidden_slots(Some("g"), &profile, &counts);
        assert_eq!(hidden.len(), 1);
        assert_eq!(hidden[0].id, "222");
        assert_eq!(hidden[0].guild_name.as_deref(), Some("Server"));
    }

    #[test]
    fn visible_slots_caps_at_ten_and_carries_member_counts() {
        let mut profile = GuildChannelConfig::default();
        for index in 0..12 {
            let id = format!("c{index}");
            profile.ordered_channel_ids.push(id.clone());
            profile.channel_names.insert(id, format!("chan{index}"));
        }
        profile.hidden_channel_ids.push("c0".to_string());
        let mut counts = HashMap::new();
        counts.insert("c1".to_string(), Some(4));

        let visible = visible_slots(Some("g"), &profile, &counts);
        assert_eq!(visible.len(), 10);
        assert_eq!(visible[0].id, "c1");
        assert_eq!(visible[0].member_count, Some(4));
        assert!(visible.iter().all(|slot| slot.id != "c0"));
    }

    #[test]
    fn move_item_reorders_in_bounds() {
        let mut items = vec![1, 2, 3];
        assert!(move_item(&mut items, 0, 2));
        assert_eq!(items, vec![2, 3, 1]);
        assert!(!move_item(&mut items, 1, 1));
        assert!(!move_item(&mut items, 0, 3));
    }
}
