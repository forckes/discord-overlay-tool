use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use crate::contract::{AccessibilityStatus, CommandAction, CommandModeExitReason, HookStatus};
use crate::state::AppState;

use super::accessibility::accessibility_status;
use super::ensure_hook_started;
use super::hook::HookSignal;

const POLL_INTERVAL: Duration = Duration::from_millis(25);
const ACCESSIBILITY_RECHECK_INTERVAL: Duration = Duration::from_secs(2);

pub fn spawn_controller(state: Arc<AppState>, rx: Receiver<HookSignal>) {
    let spawn_result = std::thread::Builder::new()
        .name("command-mode-controller".to_string())
        .spawn(move || controller_loop(state, rx));

    if let Err(error) = spawn_result {
        eprintln!("[command-mode] failed to spawn controller thread: {error}");
    }
}

fn controller_loop(state: Arc<AppState>, rx: Receiver<HookSignal>) {
    let mut last_accessibility_check = Instant::now();

    loop {
        match rx.recv_timeout(POLL_INTERVAL) {
            Ok(signal) => handle_signal(&state, signal),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        if state.runtime.expire_if_due() {
            state.exit_command_mode(CommandModeExitReason::Timeout);
        }

        state.tick_timers();

        if last_accessibility_check.elapsed() >= ACCESSIBILITY_RECHECK_INTERVAL {
            last_accessibility_check = Instant::now();
            let needs_retry = {
                let hook = state
                    .hook
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                matches!(hook.status, HookStatus::PermissionDenied) && !hook.running
            };
            if needs_retry && accessibility_status() == AccessibilityStatus::Granted {
                let _ = ensure_hook_started(&state);
            }
        }
    }
}

/// Sink used by the Enter-to-join path so it can be unit-tested without a
/// Tauri runtime.
pub trait HighlightSink {
    fn publish_action(&self, action: CommandAction);
    fn join_channel(&self, channel_id: String);
}

impl HighlightSink for AppState {
    fn publish_action(&self, action: CommandAction) {
        AppState::publish_action(self, action);
    }

    fn join_channel(&self, channel_id: String) {
        self.discord.join_channel(channel_id);
    }
}

fn finish_action(state: &Arc<AppState>, reason: CommandModeExitReason) {
    if state.close_sheet_on_action() {
        if state.runtime.is_active() {
            state.exit_command_mode(reason);
        }
    } else {
        state.touch_command_mode_activity();
    }
}

/// Publishes the resolved action payload, joins the channel, and exits Command
/// Mode with reason `join`. Never a silent swallow: when the list is empty the
/// action is still published with `channel_id: None` and Command Mode exits.
pub fn commit_highlighted_channel<S: HighlightSink + ?Sized>(
    sink: &S,
    target: Option<(String, Option<String>, String)>,
) {
    let channel_id = target.as_ref().map(|(id, _, _)| id.clone());
    sink.publish_action(CommandAction::SelectHighlightedChannel { channel_id });
    if let Some((channel_id, _, _)) = target {
        sink.join_channel(channel_id);
    }
}

fn handle_action(state: &Arc<AppState>, action: CommandAction) {
    match action {
        CommandAction::Mute => {
            state.publish_action(CommandAction::Mute);
            state.discord.toggle_mute();
            finish_action(state, CommandModeExitReason::Action);
        }
        CommandAction::Deafen => {
            state.publish_action(CommandAction::Deafen);
            state.discord.toggle_deafen();
            finish_action(state, CommandModeExitReason::Action);
        }
        CommandAction::ToggleScreenShare => {
            state.publish_action(CommandAction::ToggleScreenShare);
            super::trigger_screen_share(state.hook_shared.clone());
            finish_action(state, CommandModeExitReason::Action);
        }
        CommandAction::LeaveChannel => {
            state.publish_action(CommandAction::LeaveChannel);
            state.discord.leave_voice_channel();
            finish_action(state, CommandModeExitReason::Action);
        }
        CommandAction::ToggleChannelsExpanded => {
            state.publish_action(CommandAction::ToggleChannelsExpanded);
            let expanded = state.channels_expanded();
            state.set_channels_expanded(!expanded);
        }
        CommandAction::SelectChannel { index } => {
            state.publish_action(CommandAction::SelectChannel { index });
            if let Some(channel_id) = state.channel_id_at(index) {
                state.discord.join_channel(channel_id);
            } else {
                eprintln!("[command-mode] channel slot {index} is empty");
            }
            finish_action(state, CommandModeExitReason::Join);
        }
        CommandAction::SelectHighlightedChannel { .. } => {
            // Enter inside the hidden sub-view restores the highlighted hidden
            // channel instead of joining.
            if state.hidden_view_open() {
                let target = state.highlighted_hidden_channel();
                let channel_id = target.as_ref().map(|(id, _, _)| id.clone());
                state.publish_action(CommandAction::RestoreHighlightedChannel { channel_id });
                if let Some((channel_id, guild_id, _)) = target {
                    if let Err(error) =
                        state.restore_guild_channels(guild_id.as_deref(), Some(&channel_id))
                    {
                        eprintln!("[command-mode] failed to restore hidden channel: {error}");
                    }
                }
                return;
            }
            let target = state.highlighted_channel();
            commit_highlighted_channel(state.as_ref(), target);
            if state.close_sheet_on_action() {
                if state.runtime.is_active() {
                    state.exit_command_mode(CommandModeExitReason::Join);
                }
            } else {
                state.touch_command_mode_activity();
            }
        }
        CommandAction::MoveChannelSelection { delta } => {
            state.publish_action(CommandAction::MoveChannelSelection { delta });
            state.move_selection(delta);
        }
        CommandAction::SwapChannelSlot { delta } => {
            state.publish_action(CommandAction::SwapChannelSlot { delta });
            state.swap_selection(delta);
        }
        CommandAction::HideHighlightedChannel { .. } => {
            match state.hide_highlighted_channel() {
                Ok(channel_id) => {
                    state.publish_action(CommandAction::HideHighlightedChannel { channel_id });
                }
                Err(error) => {
                    eprintln!("[command-mode] failed to hide channel: {error}");
                    state.publish_action(CommandAction::HideHighlightedChannel { channel_id: None });
                }
            }
        }
        CommandAction::ToggleHiddenChannelsView => {
            state.publish_action(CommandAction::ToggleHiddenChannelsView);
            state.toggle_hidden_view();
        }
        CommandAction::RestoreHighlightedChannel { .. } => {
            match state.restore_highlighted_hidden_channel() {
                Ok(channel_id) => {
                    state.publish_action(CommandAction::RestoreHighlightedChannel { channel_id });
                }
                Err(error) => {
                    eprintln!("[command-mode] failed to restore highlighted channel: {error}");
                    state
                        .publish_action(CommandAction::RestoreHighlightedChannel { channel_id: None });
                }
            }
        }
        CommandAction::RestoreHiddenChannels { guild_id } => {
            let guild_id = guild_id.or_else(|| state.channels_view().guild_id);
            if let Err(error) = state.restore_guild_channels(guild_id.as_deref(), None) {
                eprintln!("[command-mode] failed to restore hidden channels: {error}");
            }
            state.publish_action(CommandAction::RestoreHiddenChannels { guild_id });
        }
        CommandAction::OpenSettings => {
            state.publish_action(CommandAction::OpenSettings);
            if let Err(error) = state.open_settings() {
                eprintln!("[command-mode] failed to open settings: {error}");
            }
        }
        CommandAction::RefreshGuildChannels => {
            state.publish_action(CommandAction::RefreshGuildChannels);
            state.sync_guild_channels();
            state.refresh_visible_member_counts();
        }
        CommandAction::MoveOverlay { dx, dy } => {
            if let Err(error) = state.move_overlay(dx, dy) {
                eprintln!("[command-mode] failed to move overlay: {error}");
            }
        }
        CommandAction::ExpandToast { .. } => {
            state.publish_action(action);
            state.expand_toast_for_reply();
        }
        CommandAction::DismissToast { message_id } => {
            state.publish_action(CommandAction::DismissToast { message_id: message_id.clone() });
            state.dismiss_toast(message_id);
        }
        CommandAction::FocusMiniChatReply => {
            state.publish_action(CommandAction::FocusMiniChatReply);
            if let Some(channel_id) = state.pinned_chat_channel_id() {
                state.begin_text_input(crate::contract::TextInputMode::MiniChatReply { channel_id });
            }
        }
        CommandAction::UnpinChat => {
            state.publish_action(CommandAction::UnpinChat);
            if let Err(error) = state.set_pinned_chat_channel(None) {
                eprintln!("[command-mode] failed to unpin chat: {error}");
            }
        }
        CommandAction::TogglePinChannel { channel_id } => {
            let target = channel_id.or_else(|| {
                state.highlighted_channel().map(|(channel_id, _, _)| channel_id)
            });
            state.publish_action(CommandAction::TogglePinChannel {
                channel_id: target.clone(),
            });
            if let Some(channel_id) = target {
                let next = if state.pinned_chat_channel_id().as_deref() == Some(channel_id.as_str()) {
                    None
                } else {
                    Some(channel_id)
                };
                if let Err(error) = state.set_pinned_chat_channel(next) {
                    eprintln!("[command-mode] failed to update pinned chat channel: {error}");
                }
            }
        }
        // Chat scrolling never exits Command Mode, regardless of
        // `closeSheetOnAction`; it only refreshes the inactivity deadline.
        CommandAction::ScrollChatUp | CommandAction::ScrollChatDown => {
            state.publish_action(action);
            state.touch_command_mode_activity();
        }
    }
}

fn handle_signal(state: &Arc<AppState>, signal: HookSignal) {
    match signal {
        HookSignal::Entered {
            expires_at_ms,
            expanded,
        } => {
            state.enter_command_mode(expanded, expires_at_ms);
        }
        HookSignal::Activity { expires_at_ms } => {
            state.publish_activity(expires_at_ms);
        }
        HookSignal::Exited { reason } => {
            state.exit_command_mode(reason);
        }
        HookSignal::ToggleHud => {
            state.toggle_hud();
        }
        HookSignal::OpenSettings => {
            state.publish_action(CommandAction::OpenSettings);
            if let Err(error) = state.open_settings() {
                eprintln!("[command-mode] failed to open settings: {error}");
            }
        }
        HookSignal::Action(action) => handle_action(state, action),
        HookSignal::DirectAction(action) => handle_action(state, action),
        HookSignal::HookFailed(message) => {
            {
                let mut hook = state
                    .hook
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                hook.running = false;
                hook.status = HookStatus::Failed {
                    message: message.clone(),
                };
            }
            if state.runtime.deactivate() {
                state.exit_command_mode(CommandModeExitReason::HookDisabled);
            }
            let accessibility = accessibility_status();
            state.publish_status(HookStatus::Failed { message }, accessibility);
        }
        HookSignal::PermissionDenied => {
            {
                let mut hook = state
                    .hook
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                hook.running = false;
                hook.status = HookStatus::PermissionDenied;
            }
            if state.runtime.deactivate() {
                state.exit_command_mode(CommandModeExitReason::HookDisabled);
            }
            state.publish_status(
                HookStatus::PermissionDenied,
                AccessibilityStatus::Denied,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct FakeSink {
        actions: RefCell<Vec<CommandAction>>,
        joined: RefCell<Vec<String>>,
    }

    impl FakeSink {
        fn new() -> Self {
            Self {
                actions: RefCell::new(Vec::new()),
                joined: RefCell::new(Vec::new()),
            }
        }
    }

    impl HighlightSink for FakeSink {
        fn publish_action(&self, action: CommandAction) {
            self.actions.borrow_mut().push(action);
        }

        fn join_channel(&self, channel_id: String) {
            self.joined.borrow_mut().push(channel_id);
        }

    }

    #[test]
    fn select_highlighted_channel_dispatches_join_and_exits_join() {
        let sink = FakeSink::new();
        commit_highlighted_channel(
            &sink,
            Some((
                "222".to_string(),
                Some("999".to_string()),
                "raid-2".to_string(),
            )),
        );

        assert_eq!(
            sink.actions.borrow().as_slice(),
            &[CommandAction::SelectHighlightedChannel {
                channel_id: Some("222".to_string())
            }]
        );
        assert_eq!(sink.joined.borrow().as_slice(), &["222".to_string()]);
    }

    #[test]
    fn select_highlighted_channel_with_empty_list_still_publishes_and_exits() {
        let sink = FakeSink::new();
        commit_highlighted_channel(&sink, None);

        assert_eq!(
            sink.actions.borrow().as_slice(),
            &[CommandAction::SelectHighlightedChannel { channel_id: None }]
        );
        assert!(sink.joined.borrow().is_empty());
    }

    fn active_state(close_sheet_on_action: bool) -> Arc<AppState> {
        let mut config = crate::config::AppConfig::default();
        config.close_sheet_on_action = close_sheet_on_action;
        let state = crate::state::test_app_state(config);
        let expires_at_ms = state.runtime.try_enter().expect("runtime enters");
        state.enter_command_mode(false, expires_at_ms);
        assert!(state.runtime.is_active());
        let _ = state.take_recorded_events();
        state
    }

    #[test]
    fn scroll_actions_publish_and_touch_activity() {
        let state = active_state(false);
        handle_action(&state, CommandAction::ScrollChatUp);
        handle_action(&state, CommandAction::ScrollChatDown);
        let events = state.take_recorded_events();
        let actions: Vec<serde_json::Value> = events
            .iter()
            .filter(|(name, _)| name == crate::contract::EVENT_COMMAND_ACTION)
            .map(|(_, payload)| payload["action"]["type"].clone())
            .collect();
        assert_eq!(
            actions,
            vec![
                serde_json::json!("scrollChatUp"),
                serde_json::json!("scrollChatDown")
            ]
        );
        let activity_count = events
            .iter()
            .filter(|(name, _)| name == crate::contract::EVENT_COMMAND_MODE_ACTIVITY)
            .count();
        assert_eq!(activity_count, 2);
        assert!(state.runtime.is_active());
        assert!(events
            .iter()
            .all(|(name, _)| name != crate::contract::EVENT_COMMAND_MODE_CHANGED));
    }

    #[test]
    fn scroll_never_exits_even_with_close_sheet_on_action() {
        for close_sheet in [true, false] {
            let state = active_state(close_sheet);
            handle_action(&state, CommandAction::ScrollChatUp);
            handle_action(&state, CommandAction::ScrollChatDown);
            let events = state.take_recorded_events();
            assert!(events
                .iter()
                .all(|(name, _)| name != crate::contract::EVENT_COMMAND_MODE_CHANGED));
            assert_eq!(
                events
                    .iter()
                    .filter(|(name, _)| name == crate::contract::EVENT_COMMAND_MODE_ACTIVITY)
                    .count(),
                2
            );
            assert!(state.runtime.is_active());
        }
    }
}
