use std::collections::HashSet;

use crate::contract::{CommandAction, CommandModeExitReason};
use crate::overlay_window::MOVE_STEP_PX;

use super::keymap::{HotkeyIntent, KeyId, Keymap, ModifierMask};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HookContext {
    pub active: bool,
    pub expanded: bool,
    pub hidden_view_open: bool,
    pub toast_visible: bool,
    pub toast_expanded: bool,
    pub mini_chat_pinned: bool,
    pub text_input_active: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MachineOutcome {
    pub swallow: bool,
    pub enter: bool,
    pub expanded_on_enter: bool,
    pub exit: Option<CommandModeExitReason>,
    pub action: Option<CommandAction>,
    /// Fresh keydown while active; resets the 10-second inactivity deadline.
    pub activity: bool,
    pub toggle_hud: bool,
    pub open_settings: bool,
    /// Direct global hotkey action; never enters Command Mode.
    pub direct_action: Option<CommandAction>,
}

pub struct HookMachine {
    pressed: HashSet<KeyId>,
    passthrough_up: HashSet<KeyId>,
    swallowed_down: HashSet<KeyId>,
    swallow_until_release: HashSet<KeyId>,
    /// Direct hotkeys latch until their trigger keyup so holding toggles once.
    direct_latched: HashSet<(KeyId, ModifierMask)>,
    was_active: bool,
}

impl Default for HookMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl HookMachine {
    pub fn new() -> Self {
        Self {
            pressed: HashSet::new(),
            passthrough_up: HashSet::new(),
            swallowed_down: HashSet::new(),
            swallow_until_release: HashSet::new(),
            direct_latched: HashSet::new(),
            was_active: false,
        }
    }

    fn held_modifiers(&self) -> ModifierMask {
        let mut mask = ModifierMask::default();
        for key in &self.pressed {
            if let Some(bit) = key.modifier_bit() {
                mask.insert(bit);
            }
        }
        mask
    }

    fn ctrl_down(&self) -> bool {
        self.held_modifiers().contains(ModifierMask::CTRL)
    }

    fn shift_down(&self) -> bool {
        self.held_modifiers().contains(ModifierMask::SHIFT)
    }

    fn arrow_action(&self, key: KeyId, expanded: bool) -> Option<CommandAction> {
        let (dx, dy) = match key {
            KeyId::Up => (0, -MOVE_STEP_PX),
            KeyId::Down => (0, MOVE_STEP_PX),
            KeyId::Left => (-MOVE_STEP_PX, 0),
            KeyId::Right => (MOVE_STEP_PX, 0),
            _ => return None,
        };

        // Collapsed arrows move the overlay regardless of modifiers.
        if !expanded || self.ctrl_down() {
            return Some(CommandAction::MoveOverlay { dx, dy });
        }

        match key {
            KeyId::Up | KeyId::Down => {
                let delta: i8 = if key == KeyId::Up { -1 } else { 1 };
                if self.shift_down() {
                    Some(CommandAction::SwapChannelSlot { delta })
                } else {
                    Some(CommandAction::MoveChannelSelection { delta })
                }
            }
            // Plain or Shift Left/Right while expanded: swallowed, no action.
            KeyId::Left | KeyId::Right => None,
            _ => None,
        }
    }

    fn action_for_key(
        &self,
        key: KeyId,
        ctx: HookContext,
        held: ModifierMask,
        keymap: &Keymap,
    ) -> Option<CommandAction> {
        // Chord resolution always uses the physical key (exact match).
        if matches!(keymap.resolve(key, held), Some(HotkeyIntent::OpenSettings)) {
            return Some(CommandAction::OpenSettings);
        }
        let expanded = ctx.expanded;
        let command_key = key.command_alias();
        match command_key {
            KeyId::KeyM => Some(CommandAction::Mute),
            KeyId::KeyD => Some(CommandAction::Deafen),
            KeyId::KeyS => Some(CommandAction::ToggleScreenShare),
            KeyId::KeyL => Some(CommandAction::LeaveChannel),
            KeyId::KeyC => Some(CommandAction::ToggleChannelsExpanded),
            KeyId::Digit1 => Some(CommandAction::SelectChannel { index: 0 }),
            KeyId::Digit2 => Some(CommandAction::SelectChannel { index: 1 }),
            KeyId::Digit3 => Some(CommandAction::SelectChannel { index: 2 }),
            KeyId::Digit4 => Some(CommandAction::SelectChannel { index: 3 }),
            KeyId::Digit5 => Some(CommandAction::SelectChannel { index: 4 }),
            KeyId::Digit6 => Some(CommandAction::SelectChannel { index: 5 }),
            KeyId::Digit7 => Some(CommandAction::SelectChannel { index: 6 }),
            KeyId::Digit8 => Some(CommandAction::SelectChannel { index: 7 }),
            KeyId::Digit9 => Some(CommandAction::SelectChannel { index: 8 }),
            KeyId::Digit0 => Some(CommandAction::SelectChannel { index: 9 }),
            KeyId::Up | KeyId::Down | KeyId::Left | KeyId::Right => {
                self.arrow_action(command_key, expanded)
            }
            // X prefers dismissing a visible toast over hiding a channel.
            KeyId::KeyX => {
                if ctx.toast_visible {
                    Some(CommandAction::DismissToast { message_id: None })
                } else if expanded {
                    Some(CommandAction::HideHighlightedChannel { channel_id: None })
                } else {
                    None
                }
            }
            KeyId::Delete | KeyId::Backspace => {
                if expanded {
                    Some(CommandAction::HideHighlightedChannel { channel_id: None })
                } else {
                    None
                }
            }
            KeyId::KeyE => {
                if ctx.toast_visible {
                    Some(CommandAction::ExpandToast { message_id: None })
                } else {
                    None
                }
            }
            KeyId::KeyT => {
                if ctx.mini_chat_pinned {
                    Some(CommandAction::FocusMiniChatReply)
                } else {
                    None
                }
            }
            KeyId::KeyP => {
                if expanded {
                    Some(CommandAction::TogglePinChannel { channel_id: None })
                } else {
                    None
                }
            }
            // PageUp/PageDown scroll the pinned mini-chat only while active and
            // pinned; unpinned they are swallowed with no action.
            KeyId::PageUp => {
                if ctx.mini_chat_pinned {
                    Some(CommandAction::ScrollChatUp)
                } else {
                    None
                }
            }
            KeyId::PageDown => {
                if ctx.mini_chat_pinned {
                    Some(CommandAction::ScrollChatDown)
                } else {
                    None
                }
            }
            // Enter resolution order: join (expanded) > restore (hidden view)
            // > expand toast (collapsed with a visible toast) > swallowed.
            KeyId::Return => {
                if expanded {
                    if ctx.hidden_view_open {
                        Some(CommandAction::RestoreHighlightedChannel { channel_id: None })
                    } else {
                        Some(CommandAction::SelectHighlightedChannel { channel_id: None })
                    }
                } else if ctx.toast_visible {
                    Some(CommandAction::ExpandToast { message_id: None })
                } else {
                    None
                }
            }
            KeyId::KeyU => {
                if expanded {
                    if self.shift_down() {
                        Some(CommandAction::RestoreHiddenChannels { guild_id: None })
                    } else {
                        Some(CommandAction::ToggleHiddenChannelsView)
                    }
                } else {
                    None
                }
            }
            KeyId::KeyR => {
                if expanded {
                    Some(CommandAction::RestoreHiddenChannels { guild_id: None })
                } else {
                    None
                }
            }
            KeyId::Comma | KeyId::KeyO => Some(CommandAction::OpenSettings),
            _ => None,
        }
    }

    pub fn handle(
        &mut self,
        key: KeyId,
        is_press: bool,
        ctx: HookContext,
        keymap: &Keymap,
    ) -> MachineOutcome {
        let mut outcome = MachineOutcome::default();

        // Reconcile an asynchronous exit (timeout or deactivation) before
        // handling the current event so held keys cannot leak repeats.
        if self.was_active && !ctx.active {
            self.exit_cleanup();
        }

        // Text Input Mode suspends the hook; belt-and-braces: even if an event
        // reaches the machine while text input is active, swallow it without
        // dispatching any Command Mode action.
        if ctx.text_input_active {
            return MachineOutcome {
                swallow: true,
                ..MachineOutcome::default()
            };
        }

        if is_press {
            let fresh = self.pressed.insert(key);

            if self.swallow_until_release.contains(&key) {
                outcome.swallow = true;
                return outcome;
            }

            if !ctx.active {
                if !fresh {
                    // Auto-repeat of a held direct trigger stays swallowed.
                    if self.direct_latched.iter().any(|(latched, _)| *latched == key) {
                        outcome.swallow = true;
                    }
                    return outcome;
                }

                let held = self.held_modifiers();
                let Some(intent) = keymap.resolve(key, held).cloned() else {
                    return outcome;
                };
                match intent {
                    HotkeyIntent::OpenCommandSheet | HotkeyIntent::OpenChannelsSheet => {
                        outcome.swallow = true;
                        outcome.enter = true;
                        outcome.expanded_on_enter =
                            matches!(intent, HotkeyIntent::OpenChannelsSheet);
                        self.passthrough_up = self
                            .pressed
                            .iter()
                            .copied()
                            .filter(|pressed_key| {
                                *pressed_key != key
                                    && !self.swallow_until_release.contains(pressed_key)
                            })
                            .collect();
                        self.swallowed_down.clear();
                        self.swallowed_down.insert(key);
                        self.was_active = true;
                    }
                    HotkeyIntent::ToggleHud => {
                        outcome.swallow = true;
                        outcome.toggle_hud = true;
                        self.swallow_until_release.insert(key);
                    }
                    HotkeyIntent::OpenSettings => {
                        outcome.swallow = true;
                        outcome.open_settings = true;
                        self.swallow_until_release.insert(key);
                    }
                    HotkeyIntent::Direct(action) => {
                        outcome.swallow = true;
                        outcome.direct_action = Some(action);
                        self.direct_latched.insert((key, held));
                    }
                }
                return outcome;
            }

            if !fresh {
                // Auto-repeat while active: swallow, no action, no extension.
                outcome.swallow = true;
                return outcome;
            }

            if key == KeyId::Escape {
                outcome.swallow = true;
                outcome.exit = Some(CommandModeExitReason::Escape);
                self.swallowed_down.insert(key);
                self.exit_cleanup();
                return outcome;
            }

            let held = self.held_modifiers();

            if matches!(
                keymap.resolve(key, held),
                Some(HotkeyIntent::OpenCommandSheet)
            ) {
                outcome.swallow = true;
                outcome.exit = Some(CommandModeExitReason::Toggle);
                self.swallowed_down.insert(key);
                self.exit_cleanup();
                return outcome;
            }

            if key == KeyId::KeyH {
                outcome.swallow = true;
                outcome.exit = Some(CommandModeExitReason::Hide);
                self.swallowed_down.insert(key);
                self.exit_cleanup();
                return outcome;
            }

            outcome.swallow = true;
            outcome.activity = true;
            self.swallowed_down.insert(key);
            outcome.action = self.action_for_key(key, ctx, held, keymap);
            if matches!(outcome.action, Some(CommandAction::OpenSettings)) {
                outcome.open_settings = true;
            }
            return outcome;
        }

        // Release
        self.pressed.remove(&key);

        if self.swallow_until_release.remove(&key) {
            outcome.swallow = true;
            return outcome;
        }

        if !ctx.active {
            if self.direct_latched.iter().any(|(latched, _)| *latched == key) {
                self.direct_latched.retain(|(latched, _)| *latched != key);
                outcome.swallow = true;
            }
            return outcome;
        }

        if self.passthrough_up.remove(&key) {
            outcome.swallow = false;
        } else {
            outcome.swallow = true;
            self.swallowed_down.remove(&key);
        }

        outcome
    }

    fn exit_cleanup(&mut self) {
        let still_held: Vec<KeyId> = self
            .swallowed_down
            .iter()
            .copied()
            .filter(|key| self.pressed.contains(key))
            .collect();
        self.swallow_until_release.extend(still_held);
        self.passthrough_up.clear();
        self.swallowed_down.clear();
        self.was_active = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{HotkeyMode, KeybindMap, KeyChord, KeybindModifier};

    fn ctrl_shift() -> ModifierMask {
        ModifierMask::from_bits(ModifierMask::CTRL | ModifierMask::SHIFT)
    }

    fn default_keymap() -> Keymap {
        Keymap::compile(HotkeyMode::CommandSheet, &KeybindMap::default()).unwrap()
    }

    fn direct_keymap(mode: HotkeyMode) -> Keymap {
        let mut map = KeybindMap::default();
        map.direct_mute = Some(KeyChord::new(
            &[KeybindModifier::Ctrl, KeybindModifier::Shift],
            "KeyM",
        ));
        Keymap::compile(mode, &map).unwrap()
    }

    fn press(
        machine: &mut HookMachine,
        key: KeyId,
        active: bool,
        expanded: bool,
        keymap: &Keymap,
    ) -> MachineOutcome {
        machine.handle(
            key,
            true,
            HookContext {
                active,
                expanded,
                ..HookContext::default()
            },
            keymap,
        )
    }

    fn release(
        machine: &mut HookMachine,
        key: KeyId,
        active: bool,
        expanded: bool,
        keymap: &Keymap,
    ) -> MachineOutcome {
        machine.handle(
            key,
            false,
            HookContext {
                active,
                expanded,
                ..HookContext::default()
            },
            keymap,
        )
    }

    fn press_chord(
        machine: &mut HookMachine,
        key: KeyId,
        keymap: &Keymap,
    ) -> MachineOutcome {
        assert!(!press(machine, KeyId::CtrlL, false, false, keymap).swallow);
        assert!(!press(machine, KeyId::ShiftL, false, false, keymap).swallow);
        press(machine, key, false, false, keymap)
    }

    fn enter_command_mode(machine: &mut HookMachine, keymap: &Keymap, expanded: bool) {
        assert!(!press(machine, KeyId::CtrlL, false, false, keymap).swallow);
        assert!(!press(machine, KeyId::ShiftL, false, false, keymap).swallow);
        let trigger = if expanded { KeyId::KeyC } else { KeyId::Space };
        let outcome = press(machine, trigger, false, false, keymap);
        assert!(outcome.swallow);
        assert!(outcome.enter);
        assert_eq!(outcome.expanded_on_enter, expanded);
        assert!(!outcome.activity);
        assert!(!outcome.toggle_hud);

        // Release the chord while active so later tests see a clean state.
        assert!(release(machine, trigger, true, expanded, keymap).swallow);
        assert!(!release(machine, KeyId::ShiftL, true, expanded, keymap).swallow);
        assert!(!release(machine, KeyId::CtrlL, true, expanded, keymap).swallow);
    }

    #[test]
    fn enters_compact_on_ctrl_shift_space_and_swallows_trigger() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, false);
    }

    #[test]
    fn enters_expanded_on_ctrl_shift_c() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, true);
    }

    #[test]
    fn ignores_space_without_chord() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        assert!(!press(&mut machine, KeyId::CtrlL, false, false, &keymap).enter);
        let space = press(&mut machine, KeyId::Space, false, false, &keymap);
        assert!(!space.swallow);
        assert!(!space.enter);
        assert!(!release(&mut machine, KeyId::Space, false, false, &keymap).swallow);
        assert!(!release(&mut machine, KeyId::CtrlL, false, false, &keymap).swallow);

        press(&mut machine, KeyId::CtrlR, false, false, &keymap);
        let ctrl_only = press(&mut machine, KeyId::Space, false, false, &keymap);
        release(&mut machine, KeyId::Space, false, false, &keymap);
        release(&mut machine, KeyId::CtrlR, false, false, &keymap);
        assert!(!ctrl_only.swallow);
        assert!(!ctrl_only.enter);
    }

    #[test]
    fn global_ctrl_shift_h_toggles_hud_and_does_not_refire_on_repeat() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        let outcome = press_chord(&mut machine, KeyId::KeyH, &keymap);
        assert!(outcome.swallow);
        assert!(outcome.toggle_hud);
        assert!(!outcome.enter);

        let repeat = press(&mut machine, KeyId::KeyH, false, false, &keymap);
        assert!(repeat.swallow);
        assert!(!repeat.toggle_hud);

        assert!(release(&mut machine, KeyId::KeyH, false, false, &keymap).swallow);
        assert!(!release(&mut machine, KeyId::ShiftL, false, false, &keymap).swallow);
        assert!(!release(&mut machine, KeyId::CtrlL, false, false, &keymap).swallow);

        let again = press_chord(&mut machine, KeyId::KeyH, &keymap);
        assert!(again.toggle_hud);
    }

    #[test]
    fn swallows_everything_while_active_and_passes_unmapped_when_inactive() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        assert!(!press(&mut machine, KeyId::KeyA, false, false, &keymap).swallow);
        assert!(!release(&mut machine, KeyId::KeyA, false, false, &keymap).swallow);
        enter_command_mode(&mut machine, &keymap, false);

        let press_outcome = press(&mut machine, KeyId::KeyA, true, false, &keymap);
        assert!(press_outcome.swallow);
        assert!(press_outcome.activity);
        assert!(press_outcome.action.is_none());

        assert!(release(&mut machine, KeyId::KeyA, true, false, &keymap).swallow);
    }

    #[test]
    fn maps_action_keys_and_zero_based_digit_slots() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, true);

        let cases = [
            (KeyId::KeyM, CommandAction::Mute),
            (KeyId::KeyD, CommandAction::Deafen),
            (KeyId::KeyS, CommandAction::ToggleScreenShare),
            (KeyId::KeyL, CommandAction::LeaveChannel),
            (KeyId::KeyC, CommandAction::ToggleChannelsExpanded),
            (KeyId::Digit1, CommandAction::SelectChannel { index: 0 }),
            (KeyId::Digit2, CommandAction::SelectChannel { index: 1 }),
            (KeyId::Digit3, CommandAction::SelectChannel { index: 2 }),
            (KeyId::Digit4, CommandAction::SelectChannel { index: 3 }),
            (KeyId::Digit5, CommandAction::SelectChannel { index: 4 }),
            (KeyId::Digit6, CommandAction::SelectChannel { index: 5 }),
            (KeyId::Digit7, CommandAction::SelectChannel { index: 6 }),
            (KeyId::Digit8, CommandAction::SelectChannel { index: 7 }),
            (KeyId::Digit9, CommandAction::SelectChannel { index: 8 }),
            (KeyId::Digit0, CommandAction::SelectChannel { index: 9 }),
            (KeyId::Comma, CommandAction::OpenSettings),
            (KeyId::KeyO, CommandAction::OpenSettings),
        ];

        for (key, expected) in cases {
            let outcome = press(&mut machine, key, true, true, &keymap);
            assert!(outcome.swallow);
            assert!(outcome.activity);
            assert_eq!(outcome.action, Some(expected));
            assert!(release(&mut machine, key, true, true, &keymap).swallow);
        }
    }

    #[test]
    fn expanded_sheet_keys_map_hide_restore_and_hidden_view() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, true);

        for key in [KeyId::Delete, KeyId::Backspace, KeyId::KeyX] {
            let outcome = press(&mut machine, key, true, true, &keymap);
            assert_eq!(
                outcome.action,
                Some(CommandAction::HideHighlightedChannel { channel_id: None })
            );
            assert!(outcome.activity);
            release(&mut machine, key, true, true, &keymap);
        }

        let toggle = press(&mut machine, KeyId::KeyU, true, true, &keymap);
        assert_eq!(
            toggle.action,
            Some(CommandAction::ToggleHiddenChannelsView)
        );
        release(&mut machine, KeyId::KeyU, true, true, &keymap);

        let restore_one = press(&mut machine, KeyId::KeyR, true, true, &keymap);
        assert_eq!(
            restore_one.action,
            Some(CommandAction::RestoreHiddenChannels { guild_id: None })
        );
        release(&mut machine, KeyId::KeyR, true, true, &keymap);

        // Shift+U restores all hidden channels instead of toggling the view.
        assert!(press(&mut machine, KeyId::ShiftL, true, true, &keymap).swallow);
        let restore_all = press(&mut machine, KeyId::KeyU, true, true, &keymap);
        assert_eq!(
            restore_all.action,
            Some(CommandAction::RestoreHiddenChannels { guild_id: None })
        );
        release(&mut machine, KeyId::KeyU, true, true, &keymap);
        release(&mut machine, KeyId::ShiftL, true, true, &keymap);

        // Collapsed: hide/restore keys are swallowed with no action.
        let mut collapsed = HookMachine::new();
        enter_command_mode(&mut collapsed, &keymap, false);
        for key in [
            KeyId::Delete,
            KeyId::Backspace,
            KeyId::KeyX,
            KeyId::KeyU,
            KeyId::KeyR,
            KeyId::Comma,
        ] {
            let outcome = press(&mut collapsed, key, true, false, &keymap);
            assert!(outcome.swallow);
            if key != KeyId::Comma {
                assert_eq!(outcome.action, None);
            }
            release(&mut collapsed, key, true, false, &keymap);
        }
    }

    #[test]
    fn collapsed_arrows_move_overlay_and_ignore_enter() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, false);

        let arrow_cases = [
            (
                KeyId::Up,
                CommandAction::MoveOverlay {
                    dx: 0,
                    dy: -MOVE_STEP_PX,
                },
            ),
            (
                KeyId::Down,
                CommandAction::MoveOverlay {
                    dx: 0,
                    dy: MOVE_STEP_PX,
                },
            ),
            (
                KeyId::Left,
                CommandAction::MoveOverlay {
                    dx: -MOVE_STEP_PX,
                    dy: 0,
                },
            ),
            (
                KeyId::Right,
                CommandAction::MoveOverlay {
                    dx: MOVE_STEP_PX,
                    dy: 0,
                },
            ),
        ];
        for (key, expected) in arrow_cases {
            let outcome = press(&mut machine, key, true, false, &keymap);
            assert!(outcome.swallow);
            assert_eq!(outcome.action, Some(expected));
            assert!(release(&mut machine, key, true, false, &keymap).swallow);
        }

        // Modifiers are ignored for collapsed arrows.
        assert!(press(&mut machine, KeyId::ShiftL, true, false, &keymap).swallow);
        let shifted_up = press(&mut machine, KeyId::Up, true, false, &keymap);
        assert_eq!(
            shifted_up.action,
            Some(CommandAction::MoveOverlay {
                dx: 0,
                dy: -MOVE_STEP_PX
            })
        );
        release(&mut machine, KeyId::Up, true, false, &keymap);
        release(&mut machine, KeyId::ShiftL, true, false, &keymap);

        // Return while collapsed is swallowed with no action.
        for key in [KeyId::Return, KeyId::NumpadEnter] {
            let outcome = press(&mut machine, key, true, false, &keymap);
            assert!(outcome.swallow);
            assert!(outcome.activity);
            assert_eq!(outcome.action, None);
            assert_eq!(outcome.exit, None);
            release(&mut machine, key, true, false, &keymap);
        }
    }

    #[test]
    fn expanded_arrows_navigate_swap_and_move_with_ctrl_precedence() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, true);

        let up = press(&mut machine, KeyId::Up, true, true, &keymap);
        assert_eq!(
            up.action,
            Some(CommandAction::MoveChannelSelection { delta: -1 })
        );
        release(&mut machine, KeyId::Up, true, true, &keymap);

        let down = press(&mut machine, KeyId::Down, true, true, &keymap);
        assert_eq!(
            down.action,
            Some(CommandAction::MoveChannelSelection { delta: 1 })
        );
        release(&mut machine, KeyId::Down, true, true, &keymap);

        // Plain Left/Right are swallowed without an action.
        for key in [KeyId::Left, KeyId::Right] {
            let outcome = press(&mut machine, key, true, true, &keymap);
            assert!(outcome.swallow);
            assert!(outcome.activity);
            assert_eq!(outcome.action, None);
            release(&mut machine, key, true, true, &keymap);
        }

        // Shift+Up/Down reorders (SwapChannelSlot).
        assert!(press(&mut machine, KeyId::ShiftL, true, true, &keymap).swallow);
        let shift_up = press(&mut machine, KeyId::Up, true, true, &keymap);
        assert_eq!(
            shift_up.action,
            Some(CommandAction::SwapChannelSlot { delta: -1 })
        );
        release(&mut machine, KeyId::Up, true, true, &keymap);
        let shift_down = press(&mut machine, KeyId::Down, true, true, &keymap);
        assert_eq!(
            shift_down.action,
            Some(CommandAction::SwapChannelSlot { delta: 1 })
        );
        release(&mut machine, KeyId::Down, true, true, &keymap);

        // Ctrl takes precedence over Shift for arrows.
        assert!(press(&mut machine, KeyId::CtrlL, true, true, &keymap).swallow);
        let ctrl_shift_up = press(&mut machine, KeyId::Up, true, true, &keymap);
        assert_eq!(
            ctrl_shift_up.action,
            Some(CommandAction::MoveOverlay {
                dx: 0,
                dy: -MOVE_STEP_PX
            })
        );
        release(&mut machine, KeyId::Up, true, true, &keymap);
        release(&mut machine, KeyId::CtrlL, true, true, &keymap);
        release(&mut machine, KeyId::ShiftL, true, true, &keymap);
    }

    #[test]
    fn expanded_enter_selects_highlighted_channel_for_return_and_numpad() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, true);

        for key in [KeyId::Return, KeyId::NumpadEnter] {
            let outcome = press(&mut machine, key, true, true, &keymap);
            assert!(outcome.swallow);
            assert!(outcome.activity);
            assert_eq!(
                outcome.action,
                Some(CommandAction::SelectHighlightedChannel { channel_id: None })
            );
            assert_eq!(outcome.exit, None);
            release(&mut machine, key, true, true, &keymap);
        }
    }

    #[test]
    fn return_with_shift_and_ctrl_held_still_selects_highlighted_channel() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, true);

        assert!(press(&mut machine, KeyId::CtrlL, true, true, &keymap).swallow);
        assert!(press(&mut machine, KeyId::ShiftL, true, true, &keymap).swallow);
        let outcome = press(&mut machine, KeyId::Return, true, true, &keymap);
        assert_eq!(
            outcome.action,
            Some(CommandAction::SelectHighlightedChannel { channel_id: None })
        );
        assert_eq!(outcome.exit, None);
    }

    #[test]
    fn enter_with_ctrl_shift_c_then_enter_selects_without_arrow_press() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        // Ctrl+Shift+C enters expanded mode and swallows the chord keyup.
        assert!(!press(&mut machine, KeyId::CtrlL, false, false, &keymap).swallow);
        assert!(!press(&mut machine, KeyId::ShiftL, false, false, &keymap).swallow);
        let entered = press(&mut machine, KeyId::KeyC, false, false, &keymap);
        assert!(entered.enter);
        assert!(entered.expanded_on_enter);
        assert!(release(&mut machine, KeyId::KeyC, true, true, &keymap).swallow);
        assert!(!release(&mut machine, KeyId::ShiftL, true, true, &keymap).swallow);
        assert!(!release(&mut machine, KeyId::CtrlL, true, true, &keymap).swallow);

        // The controller publishes expanded=true before the next keypress.
        let enter = press(&mut machine, KeyId::Return, true, true, &keymap);
        assert_eq!(
            enter.action,
            Some(CommandAction::SelectHighlightedChannel { channel_id: None })
        );
    }

    #[test]
    fn active_c_key_toggles_expanded_and_ignores_repeat() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, false);

        let outcome = press(&mut machine, KeyId::KeyC, true, false, &keymap);
        assert!(outcome.swallow);
        assert!(outcome.activity);
        assert_eq!(
            outcome.action,
            Some(CommandAction::ToggleChannelsExpanded)
        );
        assert_eq!(outcome.exit, None);

        let repeat = press(&mut machine, KeyId::KeyC, true, false, &keymap);
        assert!(repeat.swallow);
        assert!(!repeat.activity);
        assert_eq!(repeat.action, None);

        assert!(release(&mut machine, KeyId::KeyC, true, false, &keymap).swallow);
    }

    #[test]
    fn escape_and_h_exit_command_mode() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, false);
        let outcome = press(&mut machine, KeyId::Escape, true, false, &keymap);
        assert!(outcome.swallow);
        assert_eq!(outcome.exit, Some(CommandModeExitReason::Escape));
        assert!(!outcome.activity);
        assert!(release(&mut machine, KeyId::Escape, false, false, &keymap).swallow);

        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, false);
        let outcome = press(&mut machine, KeyId::KeyH, true, false, &keymap);
        assert!(outcome.swallow);
        assert_eq!(outcome.exit, Some(CommandModeExitReason::Hide));
        assert!(!outcome.activity);
    }

    #[test]
    fn open_command_sheet_chord_exits_when_active() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, false);

        assert!(press(&mut machine, KeyId::CtrlL, true, false, &keymap).swallow);
        assert!(press(&mut machine, KeyId::ShiftL, true, false, &keymap).swallow);
        let outcome = press(&mut machine, KeyId::Space, true, false, &keymap);
        assert!(outcome.swallow);
        assert_eq!(outcome.exit, Some(CommandModeExitReason::Toggle));
        assert!(!outcome.activity);
    }

    #[test]
    fn command_sheet_mode_ignores_direct_binding() {
        let keymap = direct_keymap(HotkeyMode::CommandSheet);
        let mut machine = HookMachine::new();
        let outcome = press_chord(&mut machine, KeyId::KeyM, &keymap);
        assert!(!outcome.swallow);
        assert!(!outcome.enter);
        assert!(outcome.direct_action.is_none());
    }

    #[test]
    fn direct_mode_never_enters_command_mode_and_dispatches_direct_chord() {
        let keymap = direct_keymap(HotkeyMode::DirectOnly);
        let mut machine = HookMachine::new();

        // Sheet chords are ignored in DirectOnly.
        let sheet = press_chord(&mut machine, KeyId::Space, &keymap);
        assert!(!sheet.swallow);
        assert!(!sheet.enter);
        assert!(sheet.direct_action.is_none());
        release(&mut machine, KeyId::Space, false, false, &keymap);
        release(&mut machine, KeyId::ShiftL, false, false, &keymap);
        release(&mut machine, KeyId::CtrlL, false, false, &keymap);

        // Direct binding fires immediately without entering Command Mode.
        let direct = press_chord(&mut machine, KeyId::KeyM, &keymap);
        assert!(direct.swallow);
        assert!(!direct.enter);
        assert_eq!(direct.direct_action, Some(CommandAction::Mute));
        assert!(!direct.activity);
    }

    #[test]
    fn holding_direct_mute_fires_once() {
        let keymap = direct_keymap(HotkeyMode::DirectOnly);
        let mut machine = HookMachine::new();
        assert!(!press(&mut machine, KeyId::CtrlL, false, false, &keymap).swallow);
        assert!(!press(&mut machine, KeyId::ShiftL, false, false, &keymap).swallow);
        let first = press(&mut machine, KeyId::KeyM, false, false, &keymap);
        assert_eq!(first.direct_action, Some(CommandAction::Mute));

        // Auto-repeat: swallowed, no second dispatch.
        let repeat = press(&mut machine, KeyId::KeyM, false, false, &keymap);
        assert!(repeat.swallow);
        assert!(repeat.direct_action.is_none());

        // Release is swallowed so the chord never leaks to the OS.
        assert!(release(&mut machine, KeyId::KeyM, false, false, &keymap).swallow);
        assert!(!release(&mut machine, KeyId::ShiftL, false, false, &keymap).swallow);
        assert!(!release(&mut machine, KeyId::CtrlL, false, false, &keymap).swallow);

        // A fresh press fires again.
        assert!(!press(&mut machine, KeyId::CtrlL, false, false, &keymap).swallow);
        assert!(!press(&mut machine, KeyId::ShiftL, false, false, &keymap).swallow);
        let again = press(&mut machine, KeyId::KeyM, false, false, &keymap);
        assert_eq!(again.direct_action, Some(CommandAction::Mute));
    }

    #[test]
    fn both_mode_direct_fires_while_sheet_closed_and_sheet_still_opens() {
        let keymap = direct_keymap(HotkeyMode::Both);
        let mut machine = HookMachine::new();

        let direct = press_chord(&mut machine, KeyId::KeyM, &keymap);
        assert!(direct.swallow);
        assert!(!direct.enter);
        assert_eq!(direct.direct_action, Some(CommandAction::Mute));
        release(&mut machine, KeyId::KeyM, false, false, &keymap);
        release(&mut machine, KeyId::ShiftL, false, false, &keymap);
        release(&mut machine, KeyId::CtrlL, false, false, &keymap);

        let sheet = press_chord(&mut machine, KeyId::Space, &keymap);
        assert!(sheet.swallow);
        assert!(sheet.enter);
    }

    #[test]
    fn auto_repeat_is_swallowed_without_action_or_activity() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, false);

        let first = press(&mut machine, KeyId::KeyM, true, false, &keymap);
        assert!(first.activity);
        assert_eq!(first.action, Some(CommandAction::Mute));

        let repeat = press(&mut machine, KeyId::KeyM, true, false, &keymap);
        assert!(repeat.swallow);
        assert!(!repeat.activity);
        assert_eq!(repeat.action, None);

        assert!(release(&mut machine, KeyId::KeyM, true, false, &keymap).swallow);
    }

    #[test]
    fn held_key_before_enter_passes_keyup_through() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        assert!(!press(&mut machine, KeyId::KeyW, false, false, &keymap).swallow);
        assert!(!press(&mut machine, KeyId::CtrlL, false, false, &keymap).swallow);
        assert!(!press(&mut machine, KeyId::ShiftL, false, false, &keymap).swallow);
        let space = press(&mut machine, KeyId::Space, false, false, &keymap);
        assert!(space.enter);

        let repeat = press(&mut machine, KeyId::KeyW, true, false, &keymap);
        assert!(repeat.swallow);
        assert!(!repeat.activity);

        let keyup = release(&mut machine, KeyId::KeyW, true, false, &keymap);
        assert!(!keyup.swallow);
    }

    #[test]
    fn timeout_cleanup_latches_held_keys_on_next_event() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        assert!(!press(&mut machine, KeyId::CtrlL, false, false, &keymap).swallow);
        assert!(!press(&mut machine, KeyId::ShiftL, false, false, &keymap).swallow);
        let enter = press(&mut machine, KeyId::Space, false, false, &keymap);
        assert!(enter.enter);
        let m = press(&mut machine, KeyId::KeyM, true, false, &keymap);
        assert!(m.swallow);

        // Watchdog deactivates runtime; the next event observes active == false.
        let next = release(&mut machine, KeyId::KeyM, false, false, &keymap);
        assert!(next.swallow);

        // Space was also still held when the mode timed out; its release is swallowed.
        let space_up = release(&mut machine, KeyId::Space, false, false, &keymap);
        assert!(space_up.swallow);

        // Modifier keys were passthrough; releases pass through.
        assert!(!release(&mut machine, KeyId::ShiftL, false, false, &keymap).swallow);
        assert!(!release(&mut machine, KeyId::CtrlL, false, false, &keymap).swallow);
    }

    #[test]
    fn held_chord_after_timeout_does_not_reenter_until_fresh_press() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        assert!(!press(&mut machine, KeyId::CtrlL, false, false, &keymap).swallow);
        assert!(!press(&mut machine, KeyId::ShiftL, false, false, &keymap).swallow);
        let enter = press(&mut machine, KeyId::Space, false, false, &keymap);
        assert!(enter.swallow);
        assert!(enter.enter);

        // Timeout: next event (auto-repeat of the still-held Space) observes inactive.
        let repeat = press(&mut machine, KeyId::Space, false, false, &keymap);
        assert!(repeat.swallow);
        assert!(!repeat.enter);

        let repeat_again = press(&mut machine, KeyId::Space, false, false, &keymap);
        assert!(repeat_again.swallow);
        assert!(!repeat_again.enter);

        assert!(release(&mut machine, KeyId::Space, false, false, &keymap).swallow);

        let fresh = press(&mut machine, KeyId::Space, false, false, &keymap);
        assert!(fresh.swallow);
        assert!(fresh.enter);
    }

    #[test]
    fn phase5_keys_only_resolve_while_active_and_pass_through_when_inactive() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        for key in [KeyId::KeyE, KeyId::KeyX, KeyId::KeyT, KeyId::KeyP] {
            let outcome = press(&mut machine, key, false, false, &keymap);
            assert!(!outcome.swallow);
            assert_eq!(outcome.action, None);
            assert!(!release(&mut machine, key, false, false, &keymap).swallow);
        }
    }

    #[test]
    fn phase5_toast_keys_precedence_and_gating() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, true);
        let ctx = HookContext {
            active: true,
            expanded: true,
            toast_visible: true,
            toast_expanded: false,
            mini_chat_pinned: true,
            ..HookContext::default()
        };

        let x = machine.handle(KeyId::KeyX, true, ctx, &keymap);
        assert_eq!(
            x.action,
            Some(CommandAction::DismissToast { message_id: None })
        );
        machine.handle(KeyId::KeyX, false, ctx, &keymap);

        // Without a toast, X hides the highlighted channel while expanded.
        let x_hide = press(&mut machine, KeyId::KeyX, true, true, &keymap);
        assert_eq!(
            x_hide.action,
            Some(CommandAction::HideHighlightedChannel { channel_id: None })
        );
        release(&mut machine, KeyId::KeyX, true, true, &keymap);

        let e = machine.handle(KeyId::KeyE, true, ctx, &keymap);
        assert_eq!(e.action, Some(CommandAction::ExpandToast { message_id: None }));
        machine.handle(KeyId::KeyE, false, ctx, &keymap);

        let t = machine.handle(KeyId::KeyT, true, ctx, &keymap);
        assert_eq!(t.action, Some(CommandAction::FocusMiniChatReply));
        machine.handle(KeyId::KeyT, false, ctx, &keymap);

        let p = machine.handle(KeyId::KeyP, true, ctx, &keymap);
        assert_eq!(
            p.action,
            Some(CommandAction::TogglePinChannel { channel_id: None })
        );
        machine.handle(KeyId::KeyP, false, ctx, &keymap);

        // Collapsed with no toast: E/X/T/P are swallowed without actions.
        let collapsed = HookContext {
            active: true,
            expanded: false,
            toast_visible: false,
            mini_chat_pinned: false,
            ..HookContext::default()
        };
        for key in [KeyId::KeyE, KeyId::KeyX, KeyId::KeyT, KeyId::KeyP] {
            let outcome = machine.handle(key, true, collapsed, &keymap);
            assert!(outcome.swallow);
            assert_eq!(outcome.action, None);
            machine.handle(key, false, collapsed, &keymap);
        }
    }

    #[test]
    fn enter_prefers_join_over_toast_expand_and_expands_collapsed_toast() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, true);

        let expanded_toast_ctx = HookContext {
            active: true,
            expanded: true,
            toast_visible: true,
            ..HookContext::default()
        };
        let join = machine.handle(KeyId::Return, true, expanded_toast_ctx, &keymap);
        assert_eq!(
            join.action,
            Some(CommandAction::SelectHighlightedChannel { channel_id: None })
        );
        machine.handle(KeyId::Return, false, expanded_toast_ctx, &keymap);

        let hidden_ctx = HookContext {
            active: true,
            expanded: true,
            hidden_view_open: true,
            toast_visible: true,
            ..HookContext::default()
        };
        let restore = machine.handle(KeyId::NumpadEnter, true, hidden_ctx, &keymap);
        assert_eq!(
            restore.action,
            Some(CommandAction::RestoreHighlightedChannel { channel_id: None })
        );
        machine.handle(KeyId::NumpadEnter, false, hidden_ctx, &keymap);

        // Collapsed + toast visible -> expand toast (Return and numpad Enter).
        let collapsed_toast_ctx = HookContext {
            active: true,
            expanded: false,
            toast_visible: true,
            ..HookContext::default()
        };
        for key in [KeyId::Return, KeyId::NumpadEnter] {
            let outcome = machine.handle(key, true, collapsed_toast_ctx, &keymap);
            assert_eq!(outcome.action, Some(CommandAction::ExpandToast { message_id: None }));
            machine.handle(key, false, collapsed_toast_ctx, &keymap);
        }
    }

    #[test]
    fn numpad_digits_and_decimal_resolve_through_command_alias() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, true);

        let slot = press(&mut machine, KeyId::Numpad1, true, true, &keymap);
        assert_eq!(slot.action, Some(CommandAction::SelectChannel { index: 0 }));
        release(&mut machine, KeyId::Numpad1, true, true, &keymap);

        let zero = press(&mut machine, KeyId::Numpad0, true, true, &keymap);
        assert_eq!(zero.action, Some(CommandAction::SelectChannel { index: 9 }));
        release(&mut machine, KeyId::Numpad0, true, true, &keymap);

        let hide = press(&mut machine, KeyId::NumpadDecimal, true, true, &keymap);
        assert_eq!(
            hide.action,
            Some(CommandAction::HideHighlightedChannel { channel_id: None })
        );
        release(&mut machine, KeyId::NumpadDecimal, true, true, &keymap);

        // Numpad Enter joins via the Return alias.
        let enter = press(&mut machine, KeyId::NumpadEnter, true, true, &keymap);
        assert_eq!(
            enter.action,
            Some(CommandAction::SelectHighlightedChannel { channel_id: None })
        );
        release(&mut machine, KeyId::NumpadEnter, true, true, &keymap);
    }

    #[test]
    fn text_input_active_swallows_without_actions() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        let ctx = HookContext {
            active: true,
            expanded: true,
            text_input_active: true,
            ..HookContext::default()
        };
        let outcome = machine.handle(KeyId::KeyM, true, ctx, &keymap);
        assert!(outcome.swallow);
        assert_eq!(outcome.action, None);
        assert_eq!(outcome.exit, None);
    }

    #[test]
    fn ctrl_shift_held_tracking_matches_exact_modifier_mask() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        // Ctrl+Alt+Space is not the bound Ctrl+Shift+Space chord.
        assert!(!press(&mut machine, KeyId::CtrlL, false, false, &keymap).swallow);
        assert!(!press(&mut machine, KeyId::AltL, false, false, &keymap).swallow);
        let outcome = press(&mut machine, KeyId::Space, false, false, &keymap);
        assert!(!outcome.swallow);
        assert!(!outcome.enter);
        assert_eq!(ctrl_shift(), ctrl_shift());
    }

    #[test]
    fn page_up_scrolls_only_when_active_and_pinned() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, false);

        let pinned = HookContext {
            active: true,
            mini_chat_pinned: true,
            ..HookContext::default()
        };
        let up = machine.handle(KeyId::PageUp, true, pinned, &keymap);
        assert!(up.swallow);
        assert_eq!(up.action, Some(CommandAction::ScrollChatUp));
        assert!(machine.handle(KeyId::PageUp, false, pinned, &keymap).swallow);

        let down = machine.handle(KeyId::PageDown, true, pinned, &keymap);
        assert!(down.swallow);
        assert_eq!(down.action, Some(CommandAction::ScrollChatDown));
        assert!(machine.handle(KeyId::PageDown, false, pinned, &keymap).swallow);

        let unpinned = HookContext {
            active: true,
            mini_chat_pinned: false,
            ..HookContext::default()
        };
        let up_unpinned = machine.handle(KeyId::PageUp, true, unpinned, &keymap);
        assert!(up_unpinned.swallow);
        assert_eq!(up_unpinned.action, None);
        machine.handle(KeyId::PageUp, false, unpinned, &keymap);
    }

    #[test]
    fn page_down_swallowed_without_pinned_chat() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine, &keymap, true);
        let ctx = HookContext {
            active: true,
            expanded: true,
            mini_chat_pinned: false,
            ..HookContext::default()
        };
        let outcome = machine.handle(KeyId::PageDown, true, ctx, &keymap);
        assert!(outcome.swallow);
        assert_eq!(outcome.action, None);
        assert_eq!(outcome.exit, None);
        assert!(machine.handle(KeyId::PageDown, false, ctx, &keymap).swallow);
    }

    #[test]
    fn page_keys_pass_through_when_inactive() {
        let keymap = default_keymap();
        let mut machine = HookMachine::new();
        let ctx = HookContext {
            active: false,
            mini_chat_pinned: true,
            ..HookContext::default()
        };
        let up = machine.handle(KeyId::PageUp, true, ctx, &keymap);
        assert!(!up.swallow);
        assert_eq!(up.action, None);
        let down = machine.handle(KeyId::PageDown, true, ctx, &keymap);
        assert!(!down.swallow);
        assert_eq!(down.action, None);
        assert!(!machine.handle(KeyId::PageUp, false, ctx, &keymap).swallow);
        assert!(!machine.handle(KeyId::PageDown, false, ctx, &keymap).swallow);
    }
}
