use std::collections::HashSet;

use rdev::Key;

use crate::contract::{CommandAction, CommandModeExitReason};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MachineOutcome {
    pub swallow: bool,
    pub enter: bool,
    pub exit: Option<CommandModeExitReason>,
    pub action: Option<CommandAction>,
    /// Fresh keydown while active; resets the 10-second inactivity deadline.
    pub activity: bool,
}

pub struct HookMachine {
    alt_down: bool,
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
            alt_down: false,
            pressed: HashSet::new(),
            passthrough_up: HashSet::new(),
            swallowed_down: HashSet::new(),
            swallow_until_release: HashSet::new(),
            was_active: false,
        }
    }

    pub fn handle(&mut self, key: Key, is_press: bool, active: bool) -> MachineOutcome {
        let mut outcome = MachineOutcome::default();

        // Reconcile an asynchronous exit (timeout or deactivation) before
        // handling the current event so held keys cannot leak repeats.
        if self.was_active && !active {
            self.exit_cleanup();
        }

        if matches!(key, Key::Alt | Key::AltGr) {
            if is_press {
                self.alt_down = true;
            } else {
                self.alt_down = false;
            }
        }

        if is_press {
            let fresh = self.pressed.insert(key);

            if self.swallow_until_release.contains(&key) {
                outcome.swallow = true;
                return outcome;
            }

            if !active {
                if fresh && self.alt_down && key == Key::KeyZ {
                    outcome.swallow = true;
                    outcome.enter = true;
                    self.passthrough_up = self
                        .pressed
                        .iter()
                        .copied()
                        .filter(|pressed_key| {
                            *pressed_key != Key::KeyZ
                                && !self.swallow_until_release.contains(pressed_key)
                        })
                        .collect();
                    self.swallowed_down.clear();
                    self.swallowed_down.insert(Key::KeyZ);
                    self.was_active = true;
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

            if key == Key::KeyZ && self.alt_down {
                outcome.swallow = true;
                outcome.exit = Some(CommandModeExitReason::Toggle);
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

    fn enter_command_mode(machine: &mut HookMachine) {
        let alt = press(machine, Key::Alt, false);
        assert!(!alt.swallow);
        assert!(!alt.enter);
        let z = press(machine, Key::KeyZ, false);
        assert!(z.swallow);
        assert!(z.enter);
        assert!(!z.activity);
    }

    #[test]
    fn enters_on_alt_z_and_swallows_trigger() {
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine);
    }

    #[test]
    fn ignores_z_without_alt() {
        let mut machine = HookMachine::new();
        let outcome = press(&mut machine, Key::KeyZ, false);
        assert!(!outcome.swallow);
        assert!(!outcome.enter);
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
    fn alt_z_toggles_exit() {
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine);

        // Release the initial Alt+Z so the toggle is a fresh key chord;
        // auto-repeat of the held Z is intentionally ignored.
        assert!(release(&mut machine, Key::KeyZ, true).swallow);
        assert!(!release(&mut machine, Key::Alt, true).swallow);
        let alt = press(&mut machine, Key::Alt, true);
        assert!(alt.swallow);
        assert!(alt.activity);

        let outcome = press(&mut machine, Key::KeyZ, true);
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
    fn held_z_after_exit_does_not_retrigger_or_leak() {
        let mut machine = HookMachine::new();
        enter_command_mode(&mut machine);
        let alt_up = release(&mut machine, Key::Alt, true);
        assert!(!alt_up.swallow);

        let exit = press(&mut machine, Key::Escape, true);
        assert_eq!(exit.exit, Some(CommandModeExitReason::Escape));

        // Alt is still tracked as down if it was re-pressed? Ensure explicit Alt
        // press does not let auto-repeat Z re-enter while Z remains held.
        let alt = press(&mut machine, Key::Alt, false);
        assert!(!alt.swallow);
        let repeat = press(&mut machine, Key::KeyZ, false);
        assert!(repeat.swallow);
        assert!(!repeat.enter);

        let z_up = release(&mut machine, Key::KeyZ, false);
        assert!(z_up.swallow);

        // After release, a fresh Alt+Z works again.
        let _ = release(&mut machine, Key::Alt, false);
        let alt = press(&mut machine, Key::Alt, false);
        assert!(!alt.swallow);
        let z = press(&mut machine, Key::KeyZ, false);
        assert!(z.enter);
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

        // Z was also still held when the mode timed out; its release is swallowed.
        let z_up = release(&mut machine, Key::KeyZ, false);
        assert!(z_up.swallow);

        // The latch is cleared after release.
        let alt_up = release(&mut machine, Key::Alt, false);
        assert!(!alt_up.swallow);
    }
}
