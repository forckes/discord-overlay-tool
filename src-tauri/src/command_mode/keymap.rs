use std::collections::HashMap;

use crate::contract::{
    CommandAction, HotkeyMode, KeybindAction, KeybindMap, KeybindModifier,
};

/// Canonical key identity shared by the Win32 VK hook and rdev (macOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyId {
    CtrlL,
    CtrlR,
    ShiftL,
    ShiftR,
    AltL,
    AltR,
    MetaL,
    MetaR,
    Space,
    Return,
    NumpadEnter,
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    NumpadAdd,
    NumpadSubtract,
    NumpadMultiply,
    NumpadDivide,
    NumpadDecimal,
    Escape,
    Tab,
    Backspace,
    Delete,
    Comma,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    Unknown(u32),
}

impl KeyId {
    #[cfg(test)]
    pub fn to_token(self) -> Option<&'static str> {
        Some(match self {
            KeyId::Space => "Space",
            KeyId::Return => "Return",
            KeyId::NumpadEnter => "NumpadEnter",
            KeyId::Numpad0 => "Numpad0",
            KeyId::Numpad1 => "Numpad1",
            KeyId::Numpad2 => "Numpad2",
            KeyId::Numpad3 => "Numpad3",
            KeyId::Numpad4 => "Numpad4",
            KeyId::Numpad5 => "Numpad5",
            KeyId::Numpad6 => "Numpad6",
            KeyId::Numpad7 => "Numpad7",
            KeyId::Numpad8 => "Numpad8",
            KeyId::Numpad9 => "Numpad9",
            KeyId::NumpadAdd => "NumpadAdd",
            KeyId::NumpadSubtract => "NumpadSubtract",
            KeyId::NumpadMultiply => "NumpadMultiply",
            KeyId::NumpadDivide => "NumpadDivide",
            KeyId::NumpadDecimal => "NumpadDecimal",
            KeyId::Escape => "Escape",
            KeyId::Tab => "Tab",
            KeyId::Backspace => "Backspace",
            KeyId::Delete => "Delete",
            KeyId::Comma => "Comma",
            KeyId::Up => "Up",
            KeyId::Down => "Down",
            KeyId::Left => "Left",
            KeyId::Right => "Right",
            KeyId::PageUp => "PageUp",
            KeyId::PageDown => "PageDown",
            KeyId::Digit0 => "Digit0",
            KeyId::Digit1 => "Digit1",
            KeyId::Digit2 => "Digit2",
            KeyId::Digit3 => "Digit3",
            KeyId::Digit4 => "Digit4",
            KeyId::Digit5 => "Digit5",
            KeyId::Digit6 => "Digit6",
            KeyId::Digit7 => "Digit7",
            KeyId::Digit8 => "Digit8",
            KeyId::Digit9 => "Digit9",
            KeyId::KeyA => "KeyA",
            KeyId::KeyB => "KeyB",
            KeyId::KeyC => "KeyC",
            KeyId::KeyD => "KeyD",
            KeyId::KeyE => "KeyE",
            KeyId::KeyF => "KeyF",
            KeyId::KeyG => "KeyG",
            KeyId::KeyH => "KeyH",
            KeyId::KeyI => "KeyI",
            KeyId::KeyJ => "KeyJ",
            KeyId::KeyK => "KeyK",
            KeyId::KeyL => "KeyL",
            KeyId::KeyM => "KeyM",
            KeyId::KeyN => "KeyN",
            KeyId::KeyO => "KeyO",
            KeyId::KeyP => "KeyP",
            KeyId::KeyQ => "KeyQ",
            KeyId::KeyR => "KeyR",
            KeyId::KeyS => "KeyS",
            KeyId::KeyT => "KeyT",
            KeyId::KeyU => "KeyU",
            KeyId::KeyV => "KeyV",
            KeyId::KeyW => "KeyW",
            KeyId::KeyX => "KeyX",
            KeyId::KeyY => "KeyY",
            KeyId::KeyZ => "KeyZ",
            KeyId::F1 => "F1",
            KeyId::F2 => "F2",
            KeyId::F3 => "F3",
            KeyId::F4 => "F4",
            KeyId::F5 => "F5",
            KeyId::F6 => "F6",
            KeyId::F7 => "F7",
            KeyId::F8 => "F8",
            KeyId::F9 => "F9",
            KeyId::F10 => "F10",
            KeyId::F11 => "F11",
            KeyId::F12 => "F12",
            _ => return None,
        })
    }

    pub fn from_token(token: &str) -> Option<KeyId> {
        Some(match token {
            "Space" => KeyId::Space,
            "Return" => KeyId::Return,
            "NumpadEnter" => KeyId::NumpadEnter,
            "Numpad0" => KeyId::Numpad0,
            "Numpad1" => KeyId::Numpad1,
            "Numpad2" => KeyId::Numpad2,
            "Numpad3" => KeyId::Numpad3,
            "Numpad4" => KeyId::Numpad4,
            "Numpad5" => KeyId::Numpad5,
            "Numpad6" => KeyId::Numpad6,
            "Numpad7" => KeyId::Numpad7,
            "Numpad8" => KeyId::Numpad8,
            "Numpad9" => KeyId::Numpad9,
            "NumpadAdd" => KeyId::NumpadAdd,
            "NumpadSubtract" => KeyId::NumpadSubtract,
            "NumpadMultiply" => KeyId::NumpadMultiply,
            "NumpadDivide" => KeyId::NumpadDivide,
            "NumpadDecimal" => KeyId::NumpadDecimal,
            "Escape" => KeyId::Escape,
            "Tab" => KeyId::Tab,
            "Backspace" => KeyId::Backspace,
            "Delete" => KeyId::Delete,
            "Comma" => KeyId::Comma,
            "Up" => KeyId::Up,
            "Down" => KeyId::Down,
            "Left" => KeyId::Left,
            "Right" => KeyId::Right,
            "PageUp" => KeyId::PageUp,
            "PageDown" => KeyId::PageDown,
            "Digit0" => KeyId::Digit0,
            "Digit1" => KeyId::Digit1,
            "Digit2" => KeyId::Digit2,
            "Digit3" => KeyId::Digit3,
            "Digit4" => KeyId::Digit4,
            "Digit5" => KeyId::Digit5,
            "Digit6" => KeyId::Digit6,
            "Digit7" => KeyId::Digit7,
            "Digit8" => KeyId::Digit8,
            "Digit9" => KeyId::Digit9,
            "KeyA" => KeyId::KeyA,
            "KeyB" => KeyId::KeyB,
            "KeyC" => KeyId::KeyC,
            "KeyD" => KeyId::KeyD,
            "KeyE" => KeyId::KeyE,
            "KeyF" => KeyId::KeyF,
            "KeyG" => KeyId::KeyG,
            "KeyH" => KeyId::KeyH,
            "KeyI" => KeyId::KeyI,
            "KeyJ" => KeyId::KeyJ,
            "KeyK" => KeyId::KeyK,
            "KeyL" => KeyId::KeyL,
            "KeyM" => KeyId::KeyM,
            "KeyN" => KeyId::KeyN,
            "KeyO" => KeyId::KeyO,
            "KeyP" => KeyId::KeyP,
            "KeyQ" => KeyId::KeyQ,
            "KeyR" => KeyId::KeyR,
            "KeyS" => KeyId::KeyS,
            "KeyT" => KeyId::KeyT,
            "KeyU" => KeyId::KeyU,
            "KeyV" => KeyId::KeyV,
            "KeyW" => KeyId::KeyW,
            "KeyX" => KeyId::KeyX,
            "KeyY" => KeyId::KeyY,
            "KeyZ" => KeyId::KeyZ,
            "F1" => KeyId::F1,
            "F2" => KeyId::F2,
            "F3" => KeyId::F3,
            "F4" => KeyId::F4,
            "F5" => KeyId::F5,
            "F6" => KeyId::F6,
            "F7" => KeyId::F7,
            "F8" => KeyId::F8,
            "F9" => KeyId::F9,
            "F10" => KeyId::F10,
            "F11" => KeyId::F11,
            "F12" => KeyId::F12,
            _ => return None,
        })
    }

    /// Numpad keys behave like their main-row equivalents only inside Command
    /// Mode; direct keybind chords always match the physical key exactly.
    pub fn command_alias(self) -> KeyId {
        match self {
            KeyId::Numpad0 => KeyId::Digit0,
            KeyId::Numpad1 => KeyId::Digit1,
            KeyId::Numpad2 => KeyId::Digit2,
            KeyId::Numpad3 => KeyId::Digit3,
            KeyId::Numpad4 => KeyId::Digit4,
            KeyId::Numpad5 => KeyId::Digit5,
            KeyId::Numpad6 => KeyId::Digit6,
            KeyId::Numpad7 => KeyId::Digit7,
            KeyId::Numpad8 => KeyId::Digit8,
            KeyId::Numpad9 => KeyId::Digit9,
            KeyId::NumpadEnter => KeyId::Return,
            KeyId::NumpadDecimal => KeyId::Delete,
            other => other,
        }
    }

    /// Maps a modifier key to its modifier-mask bit, if it is one.
    pub fn modifier_bit(self) -> Option<u8> {
        match self {
            KeyId::CtrlL | KeyId::CtrlR => Some(ModifierMask::CTRL),
            KeyId::ShiftL | KeyId::ShiftR => Some(ModifierMask::SHIFT),
            KeyId::AltL | KeyId::AltR => Some(ModifierMask::ALT),
            KeyId::MetaL | KeyId::MetaR => Some(ModifierMask::META),
            _ => None,
        }
    }

    /// macOS / non-Windows grab path (`rdev::Key`).
    #[cfg(not(target_os = "windows"))]
    pub fn from_rdev(key: rdev::Key) -> KeyId {
        use rdev::Key;

        match key {
            Key::ControlLeft => KeyId::CtrlL,
            Key::ControlRight => KeyId::CtrlR,
            Key::ShiftLeft => KeyId::ShiftL,
            Key::ShiftRight => KeyId::ShiftR,
            Key::Alt => KeyId::AltL,
            Key::AltGr => KeyId::AltR,
            Key::MetaLeft => KeyId::MetaL,
            Key::MetaRight => KeyId::MetaR,
            Key::Space => KeyId::Space,
            Key::Return => KeyId::Return,
            Key::KpReturn => KeyId::NumpadEnter,
            Key::Escape => KeyId::Escape,
            Key::Tab => KeyId::Tab,
            Key::Backspace => KeyId::Backspace,
            Key::Delete => KeyId::Delete,
            Key::Comma => KeyId::Comma,
            Key::UpArrow => KeyId::Up,
            Key::DownArrow => KeyId::Down,
            Key::LeftArrow => KeyId::Left,
            Key::RightArrow => KeyId::Right,
            Key::PageUp => KeyId::PageUp,
            Key::PageDown => KeyId::PageDown,
            Key::Num0 => KeyId::Digit0,
            Key::Num1 => KeyId::Digit1,
            Key::Num2 => KeyId::Digit2,
            Key::Num3 => KeyId::Digit3,
            Key::Num4 => KeyId::Digit4,
            Key::Num5 => KeyId::Digit5,
            Key::Num6 => KeyId::Digit6,
            Key::Num7 => KeyId::Digit7,
            Key::Num8 => KeyId::Digit8,
            Key::Num9 => KeyId::Digit9,
            Key::KeyA => KeyId::KeyA,
            Key::KeyB => KeyId::KeyB,
            Key::KeyC => KeyId::KeyC,
            Key::KeyD => KeyId::KeyD,
            Key::KeyE => KeyId::KeyE,
            Key::KeyF => KeyId::KeyF,
            Key::KeyG => KeyId::KeyG,
            Key::KeyH => KeyId::KeyH,
            Key::KeyI => KeyId::KeyI,
            Key::KeyJ => KeyId::KeyJ,
            Key::KeyK => KeyId::KeyK,
            Key::KeyL => KeyId::KeyL,
            Key::KeyM => KeyId::KeyM,
            Key::KeyN => KeyId::KeyN,
            Key::KeyO => KeyId::KeyO,
            Key::KeyP => KeyId::KeyP,
            Key::KeyQ => KeyId::KeyQ,
            Key::KeyR => KeyId::KeyR,
            Key::KeyS => KeyId::KeyS,
            Key::KeyT => KeyId::KeyT,
            Key::KeyU => KeyId::KeyU,
            Key::KeyV => KeyId::KeyV,
            Key::KeyW => KeyId::KeyW,
            Key::KeyX => KeyId::KeyX,
            Key::KeyY => KeyId::KeyY,
            Key::KeyZ => KeyId::KeyZ,
            Key::F1 => KeyId::F1,
            Key::F2 => KeyId::F2,
            Key::F3 => KeyId::F3,
            Key::F4 => KeyId::F4,
            Key::F5 => KeyId::F5,
            Key::F6 => KeyId::F6,
            Key::F7 => KeyId::F7,
            Key::F8 => KeyId::F8,
            Key::F9 => KeyId::F9,
            Key::F10 => KeyId::F10,
            Key::F11 => KeyId::F11,
            Key::F12 => KeyId::F12,
            Key::Kp0 => KeyId::Numpad0,
            Key::Kp1 => KeyId::Numpad1,
            Key::Kp2 => KeyId::Numpad2,
            Key::Kp3 => KeyId::Numpad3,
            Key::Kp4 => KeyId::Numpad4,
            Key::Kp5 => KeyId::Numpad5,
            Key::Kp6 => KeyId::Numpad6,
            Key::Kp7 => KeyId::Numpad7,
            Key::Kp8 => KeyId::Numpad8,
            Key::Kp9 => KeyId::Numpad9,
            Key::KpMultiply => KeyId::NumpadMultiply,
            Key::KpPlus => KeyId::NumpadAdd,
            Key::KpMinus => KeyId::NumpadSubtract,
            Key::KpDelete => KeyId::NumpadDecimal,
            Key::KpDivide => KeyId::NumpadDivide,
            Key::Unknown(code) => KeyId::Unknown(code as u32),
            _ => KeyId::Unknown(0),
        }
    }

    /// Win32 virtual-key mapping. `extended` is `LLKHF_EXTENDED`.
    #[cfg(target_os = "windows")]
    pub fn from_vk(vk: u32, extended: bool) -> KeyId {
        match vk {
            0x10 | 0xA0 => KeyId::ShiftL,
            0xA1 => KeyId::ShiftR,
            0x11 | 0xA2 => KeyId::CtrlL,
            0xA3 => KeyId::CtrlR,
            0x12 | 0xA4 => KeyId::AltL,
            0xA5 => KeyId::AltR,
            0x5B => KeyId::MetaL,
            0x5C => KeyId::MetaR,
            0x20 => KeyId::Space,
            0x0D => {
                if extended {
                    KeyId::NumpadEnter
                } else {
                    KeyId::Return
                }
            }
            0x1B => KeyId::Escape,
            0x09 => KeyId::Tab,
            0x08 => KeyId::Backspace,
            0x2E => KeyId::Delete,
            0xBC => KeyId::Comma,
            0x25 => KeyId::Left,
            0x26 => KeyId::Up,
            0x27 => KeyId::Right,
            0x28 => KeyId::Down,
            0x21 => {
                if extended {
                    KeyId::PageUp
                } else {
                    KeyId::Numpad9
                }
            }
            0x22 => {
                if extended {
                    KeyId::PageDown
                } else {
                    KeyId::Numpad3
                }
            }
            0x30 => KeyId::Digit0,
            0x31 => KeyId::Digit1,
            0x32 => KeyId::Digit2,
            0x33 => KeyId::Digit3,
            0x34 => KeyId::Digit4,
            0x35 => KeyId::Digit5,
            0x36 => KeyId::Digit6,
            0x37 => KeyId::Digit7,
            0x38 => KeyId::Digit8,
            0x39 => KeyId::Digit9,
            0x41 => KeyId::KeyA,
            0x42 => KeyId::KeyB,
            0x43 => KeyId::KeyC,
            0x44 => KeyId::KeyD,
            0x45 => KeyId::KeyE,
            0x46 => KeyId::KeyF,
            0x47 => KeyId::KeyG,
            0x48 => KeyId::KeyH,
            0x49 => KeyId::KeyI,
            0x4A => KeyId::KeyJ,
            0x4B => KeyId::KeyK,
            0x4C => KeyId::KeyL,
            0x4D => KeyId::KeyM,
            0x4E => KeyId::KeyN,
            0x4F => KeyId::KeyO,
            0x50 => KeyId::KeyP,
            0x51 => KeyId::KeyQ,
            0x52 => KeyId::KeyR,
            0x53 => KeyId::KeyS,
            0x54 => KeyId::KeyT,
            0x55 => KeyId::KeyU,
            0x56 => KeyId::KeyV,
            0x57 => KeyId::KeyW,
            0x58 => KeyId::KeyX,
            0x59 => KeyId::KeyY,
            0x5A => KeyId::KeyZ,
            0x60 => KeyId::Numpad0,
            0x61 => KeyId::Numpad1,
            0x62 => KeyId::Numpad2,
            0x63 => KeyId::Numpad3,
            0x64 => KeyId::Numpad4,
            0x65 => KeyId::Numpad5,
            0x66 => KeyId::Numpad6,
            0x67 => KeyId::Numpad7,
            0x68 => KeyId::Numpad8,
            0x69 => KeyId::Numpad9,
            0x6A => KeyId::NumpadMultiply,
            0x6B => KeyId::NumpadAdd,
            0x6C => KeyId::NumpadSubtract,
            0x6E => KeyId::NumpadDecimal,
            0x6F => KeyId::NumpadDivide,
            0x70 => KeyId::F1,
            0x71 => KeyId::F2,
            0x72 => KeyId::F3,
            0x73 => KeyId::F4,
            0x74 => KeyId::F5,
            0x75 => KeyId::F6,
            0x76 => KeyId::F7,
            0x77 => KeyId::F8,
            0x78 => KeyId::F9,
            0x79 => KeyId::F10,
            0x7A => KeyId::F11,
            0x7B => KeyId::F12,
            other => KeyId::Unknown(other),
        }
    }
}

/// Exact modifier set held or required by a chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ModifierMask(u8);

impl ModifierMask {
    #[cfg(test)]
    pub const NONE: Self = Self(0);
    pub const CTRL: u8 = 0b0001;
    pub const SHIFT: u8 = 0b0010;
    pub const ALT: u8 = 0b0100;
    pub const META: u8 = 0b1000;

    #[cfg(test)]
    pub fn from_bits(bits: u8) -> Self {
        Self(bits & 0b1111)
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn contains(self, bit: u8) -> bool {
        self.0 & bit != 0
    }

    pub fn from_modifiers(modifiers: &[KeybindModifier]) -> Self {
        let mut bits = 0u8;
        for modifier in modifiers {
            bits |= match modifier {
                KeybindModifier::Ctrl => Self::CTRL,
                KeybindModifier::Shift => Self::SHIFT,
                KeybindModifier::Alt => Self::ALT,
                KeybindModifier::Meta => Self::META,
            };
        }
        Self(bits)
    }

    pub fn insert(&mut self, bit: u8) {
        self.0 |= bit;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyIntent {
    OpenCommandSheet,
    OpenChannelsSheet,
    ToggleHud,
    OpenSettings,
    Direct(CommandAction),
}

/// Compiled from `KeybindMap` + `HotkeyMode` on every config save (hot reload).
///
/// Mode gating lives ONLY here: `command_sheet` drops `direct*` chords,
/// `direct_only` drops sheet chords (`openSettings` stays active in every
/// mode), and `both` keeps everything.
#[derive(Debug, Clone, Default)]
pub struct Keymap {
    pub chords: HashMap<(KeyId, ModifierMask), HotkeyIntent>,
}

fn intent_for(action: KeybindAction) -> HotkeyIntent {
    match action {
        KeybindAction::OpenCommandSheet => HotkeyIntent::OpenCommandSheet,
        KeybindAction::OpenChannelsSheet => HotkeyIntent::OpenChannelsSheet,
        KeybindAction::ToggleHud => HotkeyIntent::ToggleHud,
        KeybindAction::OpenSettings => HotkeyIntent::OpenSettings,
        KeybindAction::DirectMute => HotkeyIntent::Direct(CommandAction::Mute),
        KeybindAction::DirectDeafen => HotkeyIntent::Direct(CommandAction::Deafen),
        KeybindAction::DirectScreenShare => {
            HotkeyIntent::Direct(CommandAction::ToggleScreenShare)
        }
        KeybindAction::DirectLeave => HotkeyIntent::Direct(CommandAction::LeaveChannel),
        KeybindAction::DirectChannel1 => {
            HotkeyIntent::Direct(CommandAction::SelectChannel { index: 0 })
        }
        KeybindAction::DirectChannel2 => {
            HotkeyIntent::Direct(CommandAction::SelectChannel { index: 1 })
        }
        KeybindAction::DirectChannel3 => {
            HotkeyIntent::Direct(CommandAction::SelectChannel { index: 2 })
        }
        KeybindAction::DirectChannel4 => {
            HotkeyIntent::Direct(CommandAction::SelectChannel { index: 3 })
        }
        KeybindAction::DirectChannel5 => {
            HotkeyIntent::Direct(CommandAction::SelectChannel { index: 4 })
        }
        KeybindAction::DirectChannel6 => {
            HotkeyIntent::Direct(CommandAction::SelectChannel { index: 5 })
        }
        KeybindAction::DirectChannel7 => {
            HotkeyIntent::Direct(CommandAction::SelectChannel { index: 6 })
        }
        KeybindAction::DirectChannel8 => {
            HotkeyIntent::Direct(CommandAction::SelectChannel { index: 7 })
        }
        KeybindAction::DirectChannel9 => {
            HotkeyIntent::Direct(CommandAction::SelectChannel { index: 8 })
        }
        KeybindAction::DirectChannel0 => {
            HotkeyIntent::Direct(CommandAction::SelectChannel { index: 9 })
        }
        KeybindAction::DirectSendChat => {
            HotkeyIntent::Direct(CommandAction::FocusMiniChatReply)
        }
        KeybindAction::DirectUnpinChat => {
            HotkeyIntent::Direct(CommandAction::UnpinChat)
        }
        KeybindAction::DirectChatScrollUp => {
            HotkeyIntent::Direct(CommandAction::ScrollChatUp)
        }
        KeybindAction::DirectChatScrollDown => {
            HotkeyIntent::Direct(CommandAction::ScrollChatDown)
        }
    }
}

fn action_enabled(action: KeybindAction, mode: HotkeyMode) -> bool {
    match mode {
        HotkeyMode::CommandSheet => !action.is_direct(),
        HotkeyMode::DirectOnly => !action.is_sheet_chord(),
        HotkeyMode::Both => true,
    }
}

impl Keymap {
    pub fn compile(mode: HotkeyMode, map: &KeybindMap) -> Result<Keymap, String> {
        let mut keymap = Keymap {
            chords: HashMap::new(),
        };
        // (trigger, mask) -> original chord label for conflict messages.
        let mut bound: HashMap<(KeyId, ModifierMask), String> = HashMap::new();

        for action in KeybindAction::ALL {
            let Some(raw_chord) = map.get(action) else {
                continue;
            };
            let chord = raw_chord.normalized();
            let trigger = KeyId::from_token(&chord.key).ok_or_else(|| {
                format!("{} has an unknown key token \"{}\"", action.label(), chord.key)
            })?;
            if trigger == KeyId::Escape {
                return Err("Escape can never be bound".to_string());
            }
            if trigger.modifier_bit().is_some() {
                return Err(format!(
                    "{} must use a non-modifier trigger key",
                    action.label()
                ));
            }
            let mask = ModifierMask::from_modifiers(&chord.modifiers);
            if action.is_sheet_chord() && mask.is_empty() {
                return Err(format!(
                    "{} must include at least one modifier (Ctrl/Shift/Alt/Meta)",
                    action.label()
                ));
            }
            if !action_enabled(action, mode) {
                continue;
            }
            let key = (trigger, mask);
            let friendly_key = chord
                .key
                .strip_prefix("Key")
                .or_else(|| chord.key.strip_prefix("Digit"))
                .unwrap_or(chord.key.as_str());
            let mut parts: Vec<String> = chord
                .modifiers
                .iter()
                .map(|modifier| modifier.label().to_string())
                .collect();
            parts.push(friendly_key.to_string());
            let label = parts.join("+");
            if let Some(existing) = bound.get(&key) {
                return Err(format!("{} is already bound to {existing}", action.label()));
            }
            bound.insert(key, label);
            keymap.chords.insert(key, intent_for(action));
        }

        Ok(keymap)
    }

    pub fn resolve(&self, trigger: KeyId, held: ModifierMask) -> Option<&HotkeyIntent> {
        self.chords.get(&(trigger, held))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::KeyChord;

    fn chord(mods: &[KeybindModifier], key: &str) -> Option<KeyChord> {
        Some(KeyChord::new(mods, key))
    }

    fn ctrl_shift() -> ModifierMask {
        ModifierMask::from_bits(ModifierMask::CTRL | ModifierMask::SHIFT)
    }

    #[test]
    fn key_tokens_round_trip() {
        for token in [
            "Space",
            "Return",
            "NumpadEnter",
            "Numpad0",
            "Numpad1",
            "Numpad2",
            "Numpad3",
            "Numpad4",
            "Numpad5",
            "Numpad6",
            "Numpad7",
            "Numpad8",
            "Numpad9",
            "NumpadAdd",
            "NumpadSubtract",
            "NumpadMultiply",
            "NumpadDivide",
            "NumpadDecimal",
            "Escape",
            "Tab",
            "Backspace",
            "Delete",
            "Comma",
            "Up",
            "Down",
            "Left",
            "Right",
            "PageUp",
            "PageDown",
            "Digit1",
            "KeyC",
            "KeyZ",
            "F10",
        ] {
            let key = KeyId::from_token(token).unwrap();
            assert_eq!(key.to_token(), Some(token));
        }
        assert!(KeyId::from_token("NotAKey").is_none());
        assert!(KeyId::from_token("Key").is_none());
        assert!(KeyId::CtrlL.to_token().is_none());
        assert!(KeyId::Unknown(1).to_token().is_none());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn win_vk_return_and_extended_return_map_to_return_keyids() {
        assert_eq!(KeyId::from_vk(0x0D, false), KeyId::Return);
        assert_eq!(KeyId::from_vk(0x0D, true), KeyId::NumpadEnter);
        assert_eq!(KeyId::from_vk(0x08, false), KeyId::Backspace);
        assert_eq!(KeyId::from_vk(0x2E, false), KeyId::Delete);
        assert_eq!(KeyId::from_vk(0x55, false), KeyId::KeyU);
        assert_eq!(KeyId::from_vk(0x4F, false), KeyId::KeyO);
        assert_eq!(KeyId::from_vk(0xBC, false), KeyId::Comma);
        assert_eq!(KeyId::from_vk(0x79, false), KeyId::F10);
        assert_eq!(KeyId::from_vk(0x7F, false), KeyId::Unknown(0x7F));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn numpad_vk_and_rdev_mapping() {
        for digit in 0..=9u32 {
            let expected = match digit {
                0 => KeyId::Numpad0,
                1 => KeyId::Numpad1,
                2 => KeyId::Numpad2,
                3 => KeyId::Numpad3,
                4 => KeyId::Numpad4,
                5 => KeyId::Numpad5,
                6 => KeyId::Numpad6,
                7 => KeyId::Numpad7,
                8 => KeyId::Numpad8,
                _ => KeyId::Numpad9,
            };
            assert_eq!(KeyId::from_vk(0x60 + digit, false), expected);
        }
        assert_eq!(KeyId::from_vk(0x6A, false), KeyId::NumpadMultiply);
        assert_eq!(KeyId::from_vk(0x6B, false), KeyId::NumpadAdd);
        assert_eq!(KeyId::from_vk(0x6C, false), KeyId::NumpadSubtract);
        assert_eq!(KeyId::from_vk(0x6E, false), KeyId::NumpadDecimal);
        assert_eq!(KeyId::from_vk(0x6F, false), KeyId::NumpadDivide);
        // Main-row digits stay Digit0..9.
        assert_eq!(KeyId::from_vk(0x30, false), KeyId::Digit0);
        assert_eq!(KeyId::from_vk(0x39, false), KeyId::Digit9);
    }

    #[test]
    fn command_alias_maps_numpad_to_command_keys() {
        for digit in 0..=9u8 {
            let numpad = KeyId::from_token(&format!("Numpad{digit}")).unwrap();
            let digit_key = KeyId::from_token(&format!("Digit{digit}")).unwrap();
            assert_eq!(numpad.command_alias(), digit_key);
        }
        assert_eq!(KeyId::NumpadEnter.command_alias(), KeyId::Return);
        assert_eq!(KeyId::NumpadDecimal.command_alias(), KeyId::Delete);
        assert_eq!(KeyId::NumpadAdd.command_alias(), KeyId::NumpadAdd);
        assert_eq!(KeyId::KeyM.command_alias(), KeyId::KeyM);
    }

    #[test]
    fn numpad_tokens_compile_as_direct_hotkeys() {
        let mut map = KeybindMap::default();
        map.direct_deafen = chord(
            &[KeybindModifier::Ctrl, KeybindModifier::Shift],
            "Numpad5",
        );
        let keymap = Keymap::compile(HotkeyMode::Both, &map).unwrap();
        assert_eq!(
            keymap.resolve(KeyId::Numpad5, ctrl_shift()),
            Some(&HotkeyIntent::Direct(CommandAction::Deafen))
        );
        // Main-row Digit5 is not aliased during chord resolution.
        assert!(keymap.resolve(KeyId::Digit5, ctrl_shift()).is_none());
    }

    #[test]
    fn command_sheet_mode_activates_sheet_chords_and_ignores_direct_bindings() {
        let mut map = KeybindMap::default();
        map.direct_mute = chord(&[KeybindModifier::Ctrl, KeybindModifier::Shift], "KeyM");
        let keymap = Keymap::compile(HotkeyMode::CommandSheet, &map).unwrap();
        assert_eq!(
            keymap.resolve(KeyId::Space, ctrl_shift()),
            Some(&HotkeyIntent::OpenCommandSheet)
        );
        assert_eq!(
            keymap.resolve(KeyId::KeyC, ctrl_shift()),
            Some(&HotkeyIntent::OpenChannelsSheet)
        );
        assert_eq!(
            keymap.resolve(KeyId::KeyH, ctrl_shift()),
            Some(&HotkeyIntent::ToggleHud)
        );
        assert!(keymap.resolve(KeyId::KeyM, ctrl_shift()).is_none());
        // OpenSettings stays active in every mode.
        assert_eq!(
            keymap.resolve(KeyId::Comma, ctrl_shift()),
            Some(&HotkeyIntent::OpenSettings)
        );
    }

    #[test]
    fn direct_only_mode_ignores_sheet_chords_and_resolves_direct_bindings() {
        let mut map = KeybindMap::default();
        map.direct_mute = chord(&[KeybindModifier::Ctrl, KeybindModifier::Shift], "KeyM");
        // Single-key direct chords are allowed.
        map.direct_deafen = chord(&[], "F9");
        map.direct_channel1 = chord(&[KeybindModifier::Alt], "Digit1");
        map.toggle_hud = chord(&[KeybindModifier::Ctrl, KeybindModifier::Shift], "KeyH");

        let keymap = Keymap::compile(HotkeyMode::DirectOnly, &map).unwrap();
        assert!(keymap.resolve(KeyId::Space, ctrl_shift()).is_none());
        assert!(keymap.resolve(KeyId::KeyC, ctrl_shift()).is_none());
        assert!(keymap.resolve(KeyId::KeyH, ctrl_shift()).is_none());
        assert_eq!(
            keymap.resolve(KeyId::KeyM, ctrl_shift()),
            Some(&HotkeyIntent::Direct(CommandAction::Mute))
        );
        assert_eq!(
            keymap.resolve(KeyId::F9, ModifierMask::NONE),
            Some(&HotkeyIntent::Direct(CommandAction::Deafen))
        );
        assert_eq!(
            keymap.resolve(
                KeyId::Digit1,
                ModifierMask::from_bits(ModifierMask::ALT)
            ),
            Some(&HotkeyIntent::Direct(CommandAction::SelectChannel { index: 0 }))
        );
        assert_eq!(
            keymap.resolve(KeyId::Comma, ctrl_shift()),
            Some(&HotkeyIntent::OpenSettings)
        );
    }

    #[test]
    fn both_mode_activates_sheet_and_direct_chords() {
        let mut map = KeybindMap::default();
        map.direct_mute = chord(&[KeybindModifier::Ctrl, KeybindModifier::Shift], "KeyM");
        let keymap = Keymap::compile(HotkeyMode::Both, &map).unwrap();
        assert_eq!(
            keymap.resolve(KeyId::Space, ctrl_shift()),
            Some(&HotkeyIntent::OpenCommandSheet)
        );
        assert_eq!(
            keymap.resolve(KeyId::KeyM, ctrl_shift()),
            Some(&HotkeyIntent::Direct(CommandAction::Mute))
        );
        // Unbound keys resolve to nothing.
        assert!(keymap.resolve(KeyId::KeyM, ModifierMask::NONE).is_none());
        assert!(keymap.resolve(KeyId::Space, ModifierMask::NONE).is_none());
    }

    #[test]
    fn direct_send_and_unpin_chat_compile_in_direct_modes() {
        let mut map = KeybindMap::default();
        map.direct_send_chat = chord(&[KeybindModifier::Ctrl, KeybindModifier::Shift], "KeyT");
        map.direct_unpin_chat = chord(&[KeybindModifier::Ctrl, KeybindModifier::Shift], "KeyU");

        let direct = Keymap::compile(HotkeyMode::DirectOnly, &map).unwrap();
        assert_eq!(
            direct.resolve(KeyId::KeyT, ctrl_shift()),
            Some(&HotkeyIntent::Direct(CommandAction::FocusMiniChatReply))
        );
        assert_eq!(
            direct.resolve(KeyId::KeyU, ctrl_shift()),
            Some(&HotkeyIntent::Direct(CommandAction::UnpinChat))
        );

        let both = Keymap::compile(HotkeyMode::Both, &map).unwrap();
        assert_eq!(
            both.resolve(KeyId::KeyT, ctrl_shift()),
            Some(&HotkeyIntent::Direct(CommandAction::FocusMiniChatReply))
        );
    }

    #[test]
    fn direct_channel_zero_maps_to_index_nine() {
        let mut map = KeybindMap::default();
        map.direct_channel0 = chord(&[KeybindModifier::Alt], "Digit0");
        let keymap = Keymap::compile(HotkeyMode::DirectOnly, &map).unwrap();
        assert_eq!(
            keymap.resolve(KeyId::Digit0, ModifierMask::from_bits(ModifierMask::ALT)),
            Some(&HotkeyIntent::Direct(CommandAction::SelectChannel { index: 9 }))
        );
    }

    #[test]
    fn duplicate_bindings_are_rejected_with_conflict_message() {
        let mut map = KeybindMap::default();
        map.direct_mute = chord(&[KeybindModifier::Ctrl, KeybindModifier::Shift], "KeyM");
        map.direct_deafen = chord(&[KeybindModifier::Shift, KeybindModifier::Ctrl], "KeyM");
        // Ctrl+Shift order is canonicalized before comparison.
        let error = Keymap::compile(HotkeyMode::Both, &map).unwrap_err();
        assert!(error.contains("directDeafen"), "unexpected error: {error}");
        assert!(error.contains("Ctrl+Shift+M"), "unexpected error: {error}");
    }

    #[test]
    fn sheet_chords_require_a_modifier_and_escape_is_never_bindable() {
        let mut map = KeybindMap::default();
        map.open_command_sheet = chord(&[], "Space");
        let error = Keymap::compile(HotkeyMode::CommandSheet, &map).unwrap_err();
        assert!(error.contains("openCommandSheet"), "unexpected error: {error}");

        let mut map = KeybindMap::default();
        map.direct_mute = chord(&[KeybindModifier::Ctrl], "Escape");
        let error = Keymap::compile(HotkeyMode::Both, &map).unwrap_err();
        assert!(error.contains("Escape"), "unexpected error: {error}");

        let mut map = KeybindMap::default();
        map.direct_mute = chord(&[KeybindModifier::Ctrl], "Bogus");
        let error = Keymap::compile(HotkeyMode::Both, &map).unwrap_err();
        assert!(error.contains("unknown key token"), "unexpected error: {error}");
    }

    #[test]
    fn page_up_down_tokens_round_trip() {
        for token in ["PageUp", "PageDown"] {
            let key = KeyId::from_token(token).unwrap();
            assert_eq!(key.to_token(), Some(token));
        }
        assert_eq!(KeyId::from_token("PageUp"), Some(KeyId::PageUp));
        assert_eq!(KeyId::from_token("PageDown"), Some(KeyId::PageDown));
        assert_eq!(KeyId::from_token("Page"), None);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn from_vk_0x21_0x22_extended_vs_numpad() {
        assert_eq!(KeyId::from_vk(0x21, true), KeyId::PageUp);
        assert_eq!(KeyId::from_vk(0x21, false), KeyId::Numpad9);
        assert_eq!(KeyId::from_vk(0x22, true), KeyId::PageDown);
        assert_eq!(KeyId::from_vk(0x22, false), KeyId::Numpad3);
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn rdev_page_up_down_mapping() {
        assert_eq!(KeyId::from_rdev(rdev::Key::PageUp), KeyId::PageUp);
        assert_eq!(KeyId::from_rdev(rdev::Key::PageDown), KeyId::PageDown);
    }

    #[test]
    fn direct_chat_scroll_binds_compile_and_resolve() {
        let mut map = KeybindMap::default();
        map.direct_chat_scroll_up = chord(&[KeybindModifier::Ctrl, KeybindModifier::Shift], "PageUp");
        map.direct_chat_scroll_down =
            chord(&[KeybindModifier::Ctrl, KeybindModifier::Shift], "PageDown");

        let both = Keymap::compile(HotkeyMode::Both, &map).unwrap();
        assert_eq!(
            both.resolve(KeyId::PageUp, ctrl_shift()),
            Some(&HotkeyIntent::Direct(CommandAction::ScrollChatUp))
        );
        assert_eq!(
            both.resolve(KeyId::PageDown, ctrl_shift()),
            Some(&HotkeyIntent::Direct(CommandAction::ScrollChatDown))
        );
        // Modifier-less PageUp/PageDown is not bound by these chords.
        assert!(both.resolve(KeyId::PageUp, ModifierMask::NONE).is_none());

        let direct = Keymap::compile(HotkeyMode::DirectOnly, &map).unwrap();
        assert_eq!(
            direct.resolve(KeyId::PageUp, ctrl_shift()),
            Some(&HotkeyIntent::Direct(CommandAction::ScrollChatUp))
        );
        let sheet = Keymap::compile(HotkeyMode::CommandSheet, &map).unwrap();
        assert!(sheet.resolve(KeyId::PageUp, ctrl_shift()).is_none());
    }

    #[test]
    fn keybind_all_count_is_22() {
        assert_eq!(KeybindAction::ALL.len(), 22);
        assert!(KeybindAction::ALL.contains(&KeybindAction::DirectChatScrollUp));
        assert!(KeybindAction::ALL.contains(&KeybindAction::DirectChatScrollDown));
        for action in KeybindAction::ALL {
            assert!(!action.label().is_empty());
        }
    }
}
