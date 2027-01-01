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
    fn exit_join(&self);
}

impl HighlightSink for AppState {
    fn publish_action(&self, action: CommandAction) {
        AppState::publish_action(self, action);
    }

    fn join_channel(&self, channel_id: String) {
        self.discord.join_channel(channel_id);
    }

    fn exit_join(&self) {
        self.exit_command_mode(CommandModeExitReason::Join);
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
    sink.exit_join();
}

fn handle_action(state: &Arc<AppState>, action: CommandAction) {
    match action {
        CommandAction::Mute => {
            state.publish_action(CommandAction::Mute);
            state.discord.toggle_mute();
        }
        CommandAction::Deafen => {
            state.publish_action(CommandAction::Deafen);
            state.discord.toggle_deafen();
        }
        CommandAction::ToggleScreenShare => {
            state.publish_action(CommandAction::ToggleScreenShare);
            super::trigger_screen_share(state.hook_shared.clone());
        }
        CommandAction::LeaveChannel => {
            state.publish_action(CommandAction::LeaveChannel);
            state.discord.leave_voice_channel();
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
            if state.runtime.is_active() {
                state.exit_command_mode(CommandModeExitReason::Join);
            }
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
        exits: RefCell<Vec<CommandModeExitReason>>,
    }

    impl FakeSink {
        fn new() -> Self {
            Self {
                actions: RefCell::new(Vec::new()),
                joined: RefCell::new(Vec::new()),
                exits: RefCell::new(Vec::new()),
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

        fn exit_join(&self) {
            self.exits.borrow_mut().push(CommandModeExitReason::Join);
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
        assert_eq!(
            sink.exits.borrow().as_slice(),
            &[CommandModeExitReason::Join]
        );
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
        assert_eq!(
            sink.exits.borrow().as_slice(),
            &[CommandModeExitReason::Join]
        );
    }
}
