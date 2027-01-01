use std::collections::HashSet;

use rdev::Key;

use crate::contract::{CommandAction, CommandModeExitReason};
use crate::overlay_window::MOVE_STEP_PX;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MachineOutcome {
    pub swallow: bool,
    pub enter: bool,
    pub exit: Option<CommandModeExitReason>,
    pub action: Option<CommandAction>,
    /// Fresh keydown while active; resets the 10-second inactivity deadline.
    pub activity: bool,
    pub toggle_hud: bool,
}

pub struct HookMachine {
    pressed: HashSet<Key>,
    passthrough_up: HashSet<Key>,
    swallowed_down: HashSet<Key>,
    swallow_until_release: HashSet<Key>,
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
            was_active: false,
        }
    }

    fn control_down(&self) -> bool {
        self.pressed.contains(&Key::ControlLeft) || self.pressed.contains(&Key::ControlRight)
    }

    fn shift_down(&self) -> bool {
        self.pressed.contains(&Key::ShiftLeft) || self.pressed.contains(&Key::ShiftRight)
    }

    fn command_chord(&self, key: Key) -> bool {
        key == Key::Space && self.control_down() && self.shift_down()
    }

    pub fn handle(&mut self, key: Key, is_press: bool, active: bool) -> MachineOutcome {
        let mut outcome = MachineOutcome::default();

        // Reconcile an asynchronous exit (timeout or deactivation) before
        // handling the current event so held keys cannot leak repeats.
        if self.was_active && !active {
            self.exit_cleanup();
        }

        if is_press {
            let fresh = self.pressed.insert(key);

            if self.swallow_until_release.contains(&key) {
                outcome.swallow = true;
                return outcome;
            }

            if !active {
                if !fresh {
                    return outcome;
                }

                if self.command_chord(key) {
                    outcome.swallow = true;
                    outcome.enter = true;
                    self.passthrough_up = self
                        .pressed
                        .iter()
                        .copied()
                        .filter(|pressed_key| {
                            *pressed_key != Key::Space
                                && !self.swallow_until_release.contains(pressed_key)
                        })
                        .collect();
                    self.swallowed_down.clear();
                    self.swallowed_down.insert(Key::Space);
                    self.was_active = true;
                    return outcome;
                }

                if key == Key::KeyH && self.control_down() && self.shift_down() {
                    outcome.swallow = true;
                    outcome.toggle_hud = true;
                    self.swallow_until_release.insert(Key::KeyH);
                    return outcome;
                }

                return outcome;
            }

            if !fresh {
                // Auto-repeat while active: swallow, no action, no extension.
                outcome.swallow = true;
                return outcome;
            }

            if key == Key::Escape {
                outcome.swallow = true;
                outcome.exit = Some(CommandModeExitReason::Escape);
                self.swallowed_down.insert(key);
                self.exit_cleanup();
                return outcome;
            }

            if self.command_chord(key) {
                outcome.swallow = true;
                outcome.exit = Some(CommandModeExitReason::Toggle);
                self.swallowed_down.insert(key);
                self.exit_cleanup();
                return outcome;
            }

            if key == Key::KeyH {
                outcome.swallow = true;
                outcome.exit = Some(CommandModeExitReason::Hide);
                self.swallowed_down.insert(key);
                self.exit_cleanup();
                return outcome;
            }

            outcome.swallow = true;
            outcome.activity = true;
            self.swallowed_down.insert(key);
            outcome.action = match key {
                Key::KeyM => Some(CommandAction::Mute),
                Key::KeyD => Some(CommandAction::Deafen),
                Key::KeyS => Some(CommandAction::ToggleScreenShare),
                Key::Num1 => Some(CommandAction::SelectChannel { index: 1 }),
                Key::Num2 => Some(CommandAction::SelectChannel { index: 2 }),
                Key::Num3 => Some(CommandAction::SelectChannel { index: 3 }),
                Key::Num4 => Some(CommandAction::SelectChannel { index: 4 }),
                Key::Num5 => Some(CommandAction::SelectChannel { index: 5 }),
                Key::Num6 => Some(CommandAction::SelectChannel { index: 6 }),
                Key::Num7 => Some(CommandAction::SelectChannel { index: 7 }),
                Key::Num8 => Some(CommandAction::SelectChannel { index: 8 }),
                Key::Num9 => Some(CommandAction::SelectChannel { index: 9 }),
                Key::Num0 => Some(CommandAction::SelectChannel { index: 10 }),
                Key::UpArrow => Some(CommandAction::MoveOverlay {
                    dx: 0,
                    dy: -MOVE_STEP_PX,
                }),
                Key::DownArrow => Some(CommandAction::MoveOverlay {
                    dx: 0,
                    dy: MOVE_STEP_PX,
                }),
                Key::LeftArrow => Some(CommandAction::MoveOverlay {
                    dx: -MOVE_STEP_PX,
                    dy: 0,
                }),
                Key::RightArrow => Some(CommandAction::MoveOverlay {
                    dx: MOVE_STEP_PX,
                    dy: 0,
                }),
                _ => None,
            };
            return outcome;
        }

        // Release
        self.pressed.remove(&key);

        if self.swallow_until_release.remove(&key) {
            outcome.swallow = true;
            return outcome;
        }

        if !active {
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
        let still_held: Vec<Key> = self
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

    fn press(machine: &mut HookMachine, key: Key, active: bool) -> MachineOutcome {
        machine.handle(key, true, active)
    }

    fn release(machine: &mut HookMachine, key: Key, active: bool) -> MachineOutcome {
        machine.handle(key, false, active)
    }

    fn press_chord(machine: &mut HookMachine, key: Key, active: bool) -> MachineOutcome {
        assert!(!press(machine, Key::ControlLeft, active).swallow);
        assert!(!press(machine, Key::ShiftLeft, active).swallow);
        press(machine, key, active)
    }

    fn enter_command_mode(machine: &mut HookMachine) {
        let ctrl = press(machine, Key::ControlLeft, false);
        assert!(!ctrl.swallow);
        let shift = press(machine, Key::ShiftLeft, false);
        assert!(!shift.swallow);
        let space = press(machine, Key::Space, false);
        assert!(space.swallow);
        assert!(space.enter);
        assert!(!space.activity);
        assert!(!space.toggle_hud);
    }

    #[test]
    fn enters_on_ctrl_shift_space_and_swallows_trigger() {
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine);
    }

    #[test]
    fn ignores_space_without_chord() {
        let mut machine = HookMachine::new();
        assert!(!press(&mut machine, Key::ControlLeft, false).enter);
        let space = press(&mut machine, Key::Space, false);
        assert!(!space.swallow);
        assert!(!space.enter);
        assert!(!release(&mut machine, Key::Space, false).swallow);
        assert!(!release(&mut machine, Key::ControlLeft, false).swallow);

        let ctrl_only = {
            press(&mut machine, Key::ControlRight, false);
            let outcome = press(&mut machine, Key::Space, false);
            release(&mut machine, Key::Space, false);
            release(&mut machine, Key::ControlRight, false);
            outcome
        };
        assert!(!ctrl_only.swallow);
        assert!(!ctrl_only.enter);
    }

    #[test]
    fn global_ctrl_shift_h_toggles_hud_and_does_not_refire_on_repeat() {
        let mut machine = HookMachine::new();
        let outcome = press_chord(&mut machine, Key::KeyH, false);
        assert!(outcome.swallow);
        assert!(outcome.toggle_hud);
        assert!(!outcome.enter);

        let repeat = press(&mut machine, Key::KeyH, false);
        assert!(repeat.swallow);
        assert!(!repeat.toggle_hud);

        assert!(release(&mut machine, Key::KeyH, false).swallow);
        assert!(!release(&mut machine, Key::ShiftLeft, false).swallow);
        assert!(!release(&mut machine, Key::ControlLeft, false).swallow);

        // After release, a fresh chord works again.
        let again = press_chord(&mut machine, Key::KeyH, false);
        assert!(again.toggle_hud);
    }

    #[test]
    fn swallows_everything_while_active() {
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine);

        let press_outcome = press(&mut machine, Key::KeyA, true);
        assert!(press_outcome.swallow);
        assert!(press_outcome.activity);
        assert!(press_outcome.action.is_none());

        let release_outcome = release(&mut machine, Key::KeyA, true);
        assert!(release_outcome.swallow);
        assert!(!release_outcome.activity);
    }

    #[test]
    fn maps_action_keys() {
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine);

        let cases = [
            (Key::KeyM, CommandAction::Mute),
            (Key::KeyD, CommandAction::Deafen),
            (Key::KeyS, CommandAction::ToggleScreenShare),
            (Key::Num1, CommandAction::SelectChannel { index: 1 }),
            (Key::Num2, CommandAction::SelectChannel { index: 2 }),
            (Key::Num3, CommandAction::SelectChannel { index: 3 }),
            (Key::Num4, CommandAction::SelectChannel { index: 4 }),
            (Key::Num5, CommandAction::SelectChannel { index: 5 }),
            (Key::Num6, CommandAction::SelectChannel { index: 6 }),
            (Key::Num7, CommandAction::SelectChannel { index: 7 }),
            (Key::Num8, CommandAction::SelectChannel { index: 8 }),
            (Key::Num9, CommandAction::SelectChannel { index: 9 }),
            (Key::Num0, CommandAction::SelectChannel { index: 10 }),
            (
                Key::UpArrow,
                CommandAction::MoveOverlay {
                    dx: 0,
                    dy: -MOVE_STEP_PX,
                },
            ),
            (
                Key::DownArrow,
                CommandAction::MoveOverlay {
                    dx: 0,
                    dy: MOVE_STEP_PX,
                },
            ),
            (
                Key::LeftArrow,
                CommandAction::MoveOverlay {
                    dx: -MOVE_STEP_PX,
                    dy: 0,
                },
            ),
            (
                Key::RightArrow,
                CommandAction::MoveOverlay {
                    dx: MOVE_STEP_PX,
                    dy: 0,
                },
            ),
        ];

        for (key, expected) in cases {
            let outcome = press(&mut machine, key, true);
            assert!(outcome.swallow);
            assert!(outcome.activity);
            assert_eq!(outcome.action, Some(expected));
            assert!(release(&mut machine, key, true).swallow);
        }
    }

    #[test]
    fn escape_exits() {
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine);

        let outcome = press(&mut machine, Key::Escape, true);
        assert!(outcome.swallow);
        assert_eq!(outcome.exit, Some(CommandModeExitReason::Escape));
        assert!(!outcome.activity);
        assert!(release(&mut machine, Key::Escape, false).swallow);
    }

    #[test]
    fn h_exits_hide() {
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine);

        let outcome = press(&mut machine, Key::KeyH, true);
        assert!(outcome.swallow);
        assert_eq!(outcome.exit, Some(CommandModeExitReason::Hide));
        assert!(!outcome.activity);
        assert!(release(&mut machine, Key::KeyH, false).swallow);
    }

    #[test]
    fn ctrl_shift_space_toggles_exit() {
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine);

        // Release the initial trigger so a fresh chord press can exit.
        assert!(release(&mut machine, Key::Space, true).swallow);
        assert!(!release(&mut machine, Key::ShiftLeft, true).swallow);
        assert!(!release(&mut machine, Key::ControlLeft, true).swallow);

        assert!(press(&mut machine, Key::ControlLeft, true).swallow);
        assert!(press(&mut machine, Key::ShiftLeft, true).swallow);
        let outcome = press(&mut machine, Key::Space, true);
        assert!(outcome.swallow);
        assert_eq!(outcome.exit, Some(CommandModeExitReason::Toggle));
        assert!(!outcome.activity);
    }

    #[test]
    fn auto_repeat_is_swallowed_without_action_or_activity() {
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine);

        let first = press(&mut machine, Key::KeyM, true);
        assert!(first.activity);
        assert_eq!(first.action, Some(CommandAction::Mute));

        let repeat = press(&mut machine, Key::KeyM, true);
        assert!(repeat.swallow);
        assert!(!repeat.activity);
        assert_eq!(repeat.action, None);

        let release = release(&mut machine, Key::KeyM, true);
        assert!(release.swallow);
    }

    #[test]
    fn held_key_before_enter_passes_keyup_through() {
        let mut machine = HookMachine::new();
        assert!(!press(&mut machine, Key::KeyW, false).swallow);
        enter_command_mode(&mut machine);

        let repeat = press(&mut machine, Key::KeyW, true);
        assert!(repeat.swallow);
        assert!(!repeat.activity);

        let keyup = release(&mut machine, Key::KeyW, true);
        assert!(!keyup.swallow);
    }

    #[test]
    fn timeout_cleanup_latches_held_keys_on_next_event() {
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine);
        let m = press(&mut machine, Key::KeyM, true);
        assert!(m.swallow);

        // Watchdog deactivates runtime; the next event observes active == false.
        let next = release(&mut machine, Key::KeyM, false);
        assert!(next.swallow);

        // Space was also still held when the mode timed out; its release is swallowed.
        let space_up = release(&mut machine, Key::Space, false);
        assert!(space_up.swallow);

        // Modifier keys were passthrough; releases pass through.
        assert!(!release(&mut machine, Key::ShiftLeft, false).swallow);
        assert!(!release(&mut machine, Key::ControlLeft, false).swallow);
    }

    #[test]
    fn held_ctrl_shift_space_after_timeout_does_not_reenter_until_fresh_press() {
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine);

        // Timeout: next event (auto-repeat of the still-held Space) observes inactive.
        let repeat = press(&mut machine, Key::Space, false);
        assert!(repeat.swallow);
        assert!(!repeat.enter);

        // Still held: further repeat cannot re-enter.
        let repeat_again = press(&mut machine, Key::Space, false);
        assert!(repeat_again.swallow);
        assert!(!repeat_again.enter);

        // Release clears the latch.
        assert!(release(&mut machine, Key::Space, false).swallow);

        // Fresh press with modifiers still held enters again.
        let fresh = press(&mut machine, Key::Space, false);
        assert!(fresh.swallow);
        assert!(fresh.enter);
    }
}
