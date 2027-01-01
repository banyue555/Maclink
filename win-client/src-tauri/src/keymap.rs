//! Windows VK -> USB HID usage mapping plus the default client-side modifier remap
//! (`docs/protocol.md` 9.2): Left Win -> Command, Left Alt -> Option, Ctrl -> Control.

use crate::input::{MOD_COMMAND, MOD_CONTROL, MOD_OPTION, MOD_SHIFT};

pub const VK_LSHIFT: u16 = 0xA0;
pub const VK_RSHIFT: u16 = 0xA1;
pub const VK_LCONTROL: u16 = 0xA2;
pub const VK_RCONTROL: u16 = 0xA3;
pub const VK_LMENU: u16 = 0xA4;
pub const VK_RMENU: u16 = 0xA5;
pub const VK_LWIN: u16 = 0x5B;
pub const VK_RWIN: u16 = 0x5C;
pub const VK_SHIFT: u16 = 0x10;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_MENU: u16 = 0x12;
pub const VK_SPACE: u16 = 0x20;
pub const VK_ESCAPE: u16 = 0x1B;
pub const VK_TAB: u16 = 0x09;
pub const VK_RETURN: u16 = 0x0D;

/// Logical (Mac-side) modifier a physical Windows modifier key is mapped to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Logical {
    Control,
    Shift,
    Option,
    Command,
}

impl Logical {
    pub fn bit(self) -> u8 {
        match self {
            Logical::Control => MOD_CONTROL,
            Logical::Shift => MOD_SHIFT,
            Logical::Option => MOD_OPTION,
            Logical::Command => MOD_COMMAND,
        }
    }
    /// HID usage of the left/right variant of this logical modifier.
    pub fn hid(self, right: bool) -> u16 {
        let base = match self {
            Logical::Control => 0xE0,
            Logical::Shift => 0xE1,
            Logical::Option => 0xE2,
            Logical::Command => 0xE3,
        };
        if right {
            base + 4
        } else {
            base
        }
    }
}

/// Configurable modifier remap; `Default` is the protocol default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModifierRemap {
    pub lctrl: Logical,
    pub rctrl: Logical,
    pub lshift: Logical,
    pub rshift: Logical,
    pub lalt: Logical,
    pub ralt: Logical,
    pub lwin: Logical,
    pub rwin: Logical,
}

impl Default for ModifierRemap {
    fn default() -> Self {
        Self {
            lctrl: Logical::Control,
            rctrl: Logical::Control,
            lshift: Logical::Shift,
            rshift: Logical::Shift,
            lalt: Logical::Option,
            ralt: Logical::Option,
            lwin: Logical::Command,
            rwin: Logical::Command,
        }
    }
}

impl ModifierRemap {
    /// For a physical modifier VK returns `(logical, is_right_variant)`.
    pub fn lookup(&self, vk: u16) -> Option<(Logical, bool)> {
        Some(match vk {
            VK_LCONTROL => (self.lctrl, false),
            VK_RCONTROL => (self.rctrl, true),
            VK_LSHIFT => (self.lshift, false),
            VK_RSHIFT => (self.rshift, true),
            VK_LMENU => (self.lalt, false),
            VK_RMENU => (self.ralt, true),
            VK_LWIN => (self.lwin, false),
            VK_RWIN => (self.rwin, true),
            _ => return None,
        })
    }

    /// HID usage for `vk` after remapping (modifiers) or the plain table (other keys).
    pub fn hid_for(&self, vk: u16, extended: bool) -> Option<u16> {
        if let Some((logical, right)) = self.lookup(vk) {
            return Some(logical.hid(right));
        }
        vk_to_hid(vk, extended)
    }
}

/// Plain VK -> HID usage (Keyboard/Keypad page 0x07) for non-modifier keys.
/// `extended` is the E0 bit; it distinguishes numpad Enter from Return.
pub fn vk_to_hid(vk: u16, extended: bool) -> Option<u16> {
    let hid = match vk {
        0x41..=0x5A => 0x04 + (vk - 0x41),        // A-Z
        0x31..=0x39 => 0x1E + (vk - 0x31),        // 1-9
        0x30 => 0x27,                             // 0
        0x0D => {
            if extended {
                0x58 // keypad enter
            } else {
                0x28
            }
        }
        0x1B => 0x29,  // Escape
        0x08 => 0x2A,  // Backspace
        0x09 => 0x2B,  // Tab
        0x20 => 0x2C,  // Space
        0xBD => 0x2D,  // - _
        0xBB => 0x2E,  // = +
        0xDB => 0x2F,  // [
        0xDD => 0x30,  // ]
        0xDC => 0x31,  // \
        0xBA => 0x33,  // ;
        0xDE => 0x34,  // '
        0xC0 => 0x35,  // `
        0xBC => 0x36,  // ,
        0xBE => 0x37,  // .
        0xBF => 0x38,  // /
        0x14 => 0x39,  // Caps Lock
        0x70..=0x7B => 0x3A + (vk - 0x70), // F1-F12
        0x2C => 0x46,  // Print Screen
        0x91 => 0x47,  // Scroll Lock
        0x13 => 0x48,  // Pause
        0x2D => 0x49,  // Insert
        0x24 => 0x4A,  // Home
        0x21 => 0x4B,  // Page Up
        0x2E => 0x4C,  // Delete
        0x23 => 0x4D,  // End
        0x22 => 0x4E,  // Page Down
        0x27 => 0x4F,  // Right
        0x25 => 0x50,  // Left
        0x28 => 0x51,  // Down
        0x26 => 0x52,  // Up
        0x90 => 0x53,  // Num Lock
        0x6F => 0x54,  // Keypad /
        0x6A => 0x55,  // Keypad *
        0x6D => 0x56,  // Keypad -
        0x6B => 0x57,  // Keypad +
        0x61..=0x69 => 0x59 + (vk - 0x61), // Keypad 1-9
        0x60 => 0x62,  // Keypad 0
        0x6E => 0x63,  // Keypad .
        0xE2 => 0x64,  // ISO backslash
        0x5D => 0x65,  // Application / Menu
        0x7C..=0x87 => 0x68 + (vk - 0x7C), // F13-F24
        _ => return None,
    };
    Some(hid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_table_entries() {
        // docs/protocol.md 9.2 table
        assert_eq!(vk_to_hid(0x41, false), Some(0x04)); // A
        assert_eq!(vk_to_hid(0x0D, false), Some(0x28)); // Return
        assert_eq!(vk_to_hid(0x1B, false), Some(0x29)); // Escape
        assert_eq!(vk_to_hid(0x20, false), Some(0x2C)); // Space
        let r = ModifierRemap::default();
        assert_eq!(r.hid_for(VK_LCONTROL, false), Some(0xE0));
        assert_eq!(r.hid_for(VK_LSHIFT, false), Some(0xE1));
        assert_eq!(r.hid_for(VK_LMENU, false), Some(0xE2));
        assert_eq!(r.hid_for(VK_LWIN, false), Some(0xE3));
    }

    #[test]
    fn default_remap_is_win_to_command_alt_to_option() {
        let r = ModifierRemap::default();
        assert_eq!(r.lookup(VK_LWIN), Some((Logical::Command, false)));
        assert_eq!(r.lookup(VK_RWIN), Some((Logical::Command, true)));
        assert_eq!(r.lookup(VK_LMENU), Some((Logical::Option, false)));
        assert_eq!(r.lookup(VK_RMENU), Some((Logical::Option, true)));
        assert_eq!(r.lookup(VK_LCONTROL), Some((Logical::Control, false)));
        assert_eq!(r.lookup(0x41), None);
        assert_eq!(Logical::Command.bit(), MOD_COMMAND);
        assert_eq!(Logical::Option.bit(), MOD_OPTION);
    }

    #[test]
    fn right_variants_map_to_e4_to_e7() {
        let r = ModifierRemap::default();
        assert_eq!(r.hid_for(VK_RCONTROL, true), Some(0xE4));
        assert_eq!(r.hid_for(VK_RSHIFT, false), Some(0xE5));
        assert_eq!(r.hid_for(VK_RMENU, true), Some(0xE6));
        assert_eq!(r.hid_for(VK_RWIN, true), Some(0xE7));
    }

    #[test]
    fn custom_remap_swaps_win_and_alt() {
        let r = ModifierRemap {
            lwin: Logical::Option,
            lalt: Logical::Command,
            ..ModifierRemap::default()
        };
        assert_eq!(r.hid_for(VK_LWIN, false), Some(0xE2));
        assert_eq!(r.hid_for(VK_LMENU, false), Some(0xE3));
    }

    #[test]
    fn ranges_are_contiguous() {
        assert_eq!(vk_to_hid(0x5A, false), Some(0x1D)); // Z
        assert_eq!(vk_to_hid(0x31, false), Some(0x1E)); // 1
        assert_eq!(vk_to_hid(0x30, false), Some(0x27)); // 0
        assert_eq!(vk_to_hid(0x70, false), Some(0x3A)); // F1
        assert_eq!(vk_to_hid(0x7B, false), Some(0x45)); // F12
        assert_eq!(vk_to_hid(0x26, true), Some(0x52)); // Up
        assert_eq!(vk_to_hid(0x0D, true), Some(0x58)); // keypad enter
        assert_eq!(vk_to_hid(0xFF, false), None);
    }
}
