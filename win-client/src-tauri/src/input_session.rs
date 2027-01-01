//! Keyboard/mouse input session: turns raw Windows key events into protocol `input` packets,
//! tracks pressed keys (so they can be released on disconnect / leaving Mac Mode) and keeps the
//! single per-channel `seq` counter shared with mouse packets.

use std::collections::BTreeMap;

use crate::input::{
    ButtonAction, InputEncoder, KeyAction, KeyEvent, MouseButton, ScrollUnit, MAC_KEYCODE_UNKNOWN,
    MOD_CAPS_LOCK,
};
use crate::keymap::{ModifierRemap, VK_ESCAPE, VK_SPACE};

/// A raw keyboard event as delivered by the low-level hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawKey {
    pub vk: u16,
    pub scancode: u16,
    pub extended: bool,
    pub down: bool,
}

#[derive(Debug, Clone, Copy)]
struct Pressed {
    vk: u16,
    scancode: u16,
    extended: bool,
}

#[derive(Debug)]
pub struct InputSession {
    encoder: InputEncoder,
    remap: ModifierRemap,
    /// hid usage -> key info
    pressed: BTreeMap<u16, Pressed>,
}

impl Default for InputSession {
    fn default() -> Self {
        Self::new()
    }
}

impl InputSession {
    pub fn new() -> Self {
        Self {
            encoder: InputEncoder::new(),
            remap: ModifierRemap::default(),
            pressed: BTreeMap::new(),
        }
    }

    pub fn set_remap(&mut self, remap: ModifierRemap) {
        self.remap = remap;
    }

    fn modifiers(&self, caps_on: bool) -> u8 {
        let mut m = 0u8;
        for (hid, p) in &self.pressed {
            // modifier HIDs are 0xE0..=0xE7
            if (0xE0..=0xE7).contains(hid) {
                if let Some((logical, _)) = self.remap.lookup(p.vk) {
                    m |= logical.bit();
                }
            }
        }
        if caps_on {
            m |= MOD_CAPS_LOCK;
        }
        m
    }

    fn ctrl_alt_down(&self) -> bool {
        let mut ctrl = false;
        let mut alt = false;
        for p in self.pressed.values() {
            match p.vk {
                crate::keymap::VK_LCONTROL | crate::keymap::VK_RCONTROL => ctrl = true,
                crate::keymap::VK_LMENU | crate::keymap::VK_RMENU => alt = true,
                _ => {}
            }
        }
        ctrl && alt
    }

    /// Encode a raw key event. Returns `None` when the key is unmappable (logged by caller),
    /// is a stray key-up, or is one of the local-only hotkey chords (Ctrl+Alt+Space / Ctrl+Alt+Esc),
    /// which must never be sent to the Host as normal keys.
    pub fn on_raw_key(&mut self, raw: RawKey, caps_on: bool) -> Option<Vec<u8>> {
        let hid = self.remap.hid_for(raw.vk, raw.extended)?;

        if raw.down
            && (raw.vk == VK_SPACE || raw.vk == VK_ESCAPE)
            && self.ctrl_alt_down()
        {
            return None;
        }

        let action = if raw.down {
            if self.pressed.contains_key(&hid) {
                KeyAction::Repeat
            } else {
                self.pressed.insert(
                    hid,
                    Pressed { vk: raw.vk, scancode: raw.scancode, extended: raw.extended },
                );
                KeyAction::Down
            }
        } else {
            self.pressed.remove(&hid)?;
            KeyAction::Up
        };

        Some(self.encoder.key(&KeyEvent {
            action,
            modifiers: self.modifiers(caps_on),
            hid_usage: hid,
            win_vk: raw.vk,
            win_scancode: raw.scancode,
            mac_keycode: MAC_KEYCODE_UNKNOWN,
            extended: raw.extended,
        }))
    }

    /// Key-up packets for everything still held; clears the pressed set.
    pub fn release_all(&mut self, caps_on: bool) -> Vec<Vec<u8>> {
        let held: Vec<(u16, Pressed)> = self.pressed.iter().map(|(h, p)| (*h, *p)).collect();
        self.pressed.clear();
        let mods = if caps_on { MOD_CAPS_LOCK } else { 0 };
        held.into_iter()
            .map(|(hid, p)| {
                self.encoder.key(&KeyEvent {
                    action: KeyAction::Up,
                    modifiers: mods,
                    hid_usage: hid,
                    win_vk: p.vk,
                    win_scancode: p.scancode,
                    mac_keycode: MAC_KEYCODE_UNKNOWN,
                    extended: p.extended,
                })
            })
            .collect()
    }

    pub fn pressed_count(&self) -> usize {
        self.pressed.len()
    }

    pub fn mouse_move_abs(&mut self, buttons: u16, x: f32, y: f32) -> Vec<u8> {
        self.encoder.mouse_move_abs(buttons, x, y)
    }
    pub fn mouse_move_rel(&mut self, buttons: u16, dx: i32, dy: i32) -> Vec<u8> {
        self.encoder.mouse_move_rel(buttons, dx, dy)
    }
    pub fn mouse_button(
        &mut self,
        button: MouseButton,
        action: ButtonAction,
        clicks: u8,
        x: f32,
        y: f32,
    ) -> Vec<u8> {
        self.encoder.mouse_button(button, action, clicks, x, y)
    }
    pub fn scroll(&mut self, unit: ScrollUnit, natural: bool, dx: f32, dy: f32) -> Vec<u8> {
        self.encoder.scroll(unit, natural, dx, dy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{MOD_COMMAND, MOD_OPTION};
    use crate::keymap::{VK_LCONTROL, VK_LMENU, VK_LWIN};

    fn k(vk: u16, down: bool) -> RawKey {
        RawKey { vk, scancode: 0x10, extended: false, down }
    }

    #[test]
    fn win_and_alt_map_to_command_and_option_modifiers() {
        let mut s = InputSession::new();
        let p = s.on_raw_key(k(VK_LWIN, true), false).unwrap();
        assert_eq!(p[8], 0); // down
        assert_eq!(p[9], MOD_COMMAND);
        assert_eq!(u16::from_le_bytes([p[10], p[11]]), 0xE3);
        let p = s.on_raw_key(k(VK_LMENU, true), false).unwrap();
        assert_eq!(p[9], MOD_COMMAND | MOD_OPTION);
        assert_eq!(u16::from_le_bytes([p[10], p[11]]), 0xE2);
        let p = s.on_raw_key(k(0x43, true), false).unwrap(); // C
        assert_eq!(p[9], MOD_COMMAND | MOD_OPTION);
        assert_eq!(u16::from_le_bytes([p[10], p[11]]), 0x06);
        let p = s.on_raw_key(k(VK_LWIN, false), false).unwrap();
        assert_eq!(p[8], 1);
        assert_eq!(p[9], MOD_OPTION);
    }

    #[test]
    fn repeat_and_stray_up() {
        let mut s = InputSession::new();
        assert!(s.on_raw_key(k(0x41, false), false).is_none()); // stray up dropped
        let d = s.on_raw_key(k(0x41, true), false).unwrap();
        let r = s.on_raw_key(k(0x41, true), false).unwrap();
        assert_eq!(d[8], 0);
        assert_eq!(r[8], 2);
        assert_eq!(u16::from_le_bytes([r[2], r[3]]) & 2, 2);
    }

    #[test]
    fn hotkey_chords_are_never_sent_as_normal_keys() {
        let mut s = InputSession::new();
        s.on_raw_key(k(VK_LCONTROL, true), false).unwrap();
        s.on_raw_key(k(VK_LMENU, true), false).unwrap();
        assert!(s.on_raw_key(k(VK_SPACE, true), false).is_none());
        assert!(s.on_raw_key(k(VK_ESCAPE, true), false).is_none());
        // Space alone is a normal key.
        let mut s2 = InputSession::new();
        assert!(s2.on_raw_key(k(VK_SPACE, true), false).is_some());
    }

    #[test]
    fn release_all_emits_up_for_held_keys() {
        let mut s = InputSession::new();
        s.on_raw_key(k(VK_LWIN, true), false).unwrap();
        s.on_raw_key(k(0x41, true), false).unwrap();
        let ups = s.release_all(false);
        assert_eq!(ups.len(), 2);
        assert!(ups.iter().all(|p| p[8] == 1 && p.len() == 18));
        assert_eq!(s.pressed_count(), 0);
        assert!(s.release_all(false).is_empty());
    }

    #[test]
    fn unmappable_keys_are_skipped() {
        let mut s = InputSession::new();
        assert!(s.on_raw_key(k(0xFF, true), false).is_none());
    }

    #[test]
    fn seq_is_shared_between_keys_and_mouse() {
        let mut s = InputSession::new();
        let a = s.on_raw_key(k(0x41, true), false).unwrap();
        let b = s.mouse_move_abs(0, 0.1, 0.2);
        let c = s.scroll(ScrollUnit::Line, false, 0.0, 1.0);
        let seq = |p: &Vec<u8>| u32::from_le_bytes([p[4], p[5], p[6], p[7]]);
        assert_eq!((seq(&a), seq(&b), seq(&c)), (0, 1, 2));
    }

    #[test]
    fn caps_lock_bit() {
        let mut s = InputSession::new();
        let p = s.on_raw_key(k(0x41, true), true).unwrap();
        assert_eq!(p[9] & MOD_CAPS_LOCK, MOD_CAPS_LOCK);
    }
}
