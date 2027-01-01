//! Pure decision logic of the low-level keyboard hook (no Win32 calls, fully unit-testable).
//!
//! The Win32 callback in `hook.rs` must not block: it only feeds events into
//! [`HookLogic::process`], returns the `swallow` flag to Windows and posts the resulting
//! [`HookAction`] over a channel.

use crate::input_session::RawKey;
use crate::keymap::{
    VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LWIN, VK_RCONTROL, VK_RMENU, VK_RWIN, VK_SPACE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookAction {
    /// Ctrl+Alt+Space
    ToggleMacMode,
    /// Ctrl+Alt+Esc
    EmergencyRelease,
    /// A normal key to forward to the Host.
    Key(RawKey),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HookDecision {
    /// `true`: do not pass the event on to Windows (Alt+Tab, Win, ... must not fire locally).
    pub swallow: bool,
    pub action: Option<HookAction>,
}

const PASS: HookDecision = HookDecision { swallow: false, action: None };

#[derive(Debug)]
pub struct HookLogic {
    held: [bool; 256],
    /// Keys that were already down when the hook was installed. Windows saw their key-down, so it
    /// must also see the key-up (otherwise Ctrl/Alt would look stuck after leaving Mac Mode).
    preheld: [bool; 256],
    /// Hotkey keys (Space/Esc) whose key-down we consumed; their key-up is consumed too.
    hotkey_down: [bool; 256],
}

impl Default for HookLogic {
    fn default() -> Self {
        Self::new()
    }
}

impl HookLogic {
    pub fn new() -> Self {
        Self { held: [false; 256], preheld: [false; 256], hotkey_down: [false; 256] }
    }

    /// Call at hook install time with the keys that are physically down right now.
    pub fn reset_with_held(&mut self, held_vks: &[u16]) {
        self.held = [false; 256];
        self.preheld = [false; 256];
        self.hotkey_down = [false; 256];
        for &vk in held_vks {
            if (vk as usize) < 256 {
                self.held[vk as usize] = true;
                self.preheld[vk as usize] = true;
            }
        }
    }

    fn ctrl(&self) -> bool {
        self.held[VK_LCONTROL as usize] || self.held[VK_RCONTROL as usize]
    }
    fn alt(&self) -> bool {
        self.held[VK_LMENU as usize] || self.held[VK_RMENU as usize]
    }

    /// Process one hook event while Mac Mode is active.
    pub fn process(&mut self, raw: RawKey, injected: bool) -> HookDecision {
        if injected || raw.vk >= 256 {
            return PASS;
        }
        let i = raw.vk as usize;
        let was_down = self.held[i];
        self.held[i] = raw.down;

        // Local hotkeys: always consumed, never forwarded.
        if raw.down && (raw.vk == VK_SPACE || raw.vk == VK_ESCAPE) && self.ctrl() && self.alt() {
            self.hotkey_down[i] = true;
            let action = if was_down {
                None // auto-repeat of the chord key: do not re-trigger
            } else if raw.vk == VK_SPACE {
                Some(HookAction::ToggleMacMode)
            } else {
                Some(HookAction::EmergencyRelease)
            };
            return HookDecision { swallow: true, action };
        }
        if !raw.down && self.hotkey_down[i] {
            self.hotkey_down[i] = false;
            return HookDecision { swallow: true, action: None };
        }

        if self.preheld[i] {
            if raw.down {
                // auto-repeat of a modifier Windows already knows about: drop it silently
                return HookDecision { swallow: true, action: None };
            }
            self.preheld[i] = false;
            return PASS; // let Windows see the matching key-up
        }

        // Mac Mode: swallow everything (Alt+Tab, Win, Win+Space, ...) and forward to the Host.
        HookDecision { swallow: true, action: Some(HookAction::Key(raw)) }
    }
}

/// Modifier VKs worth sampling at install time (for [`HookLogic::reset_with_held`]).
pub const WATCHED_MODIFIERS: [u16; 6] =
    [VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN];

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(vk: u16, down: bool) -> RawKey {
        RawKey { vk, scancode: 0, extended: false, down }
    }

    #[test]
    fn alt_tab_and_win_are_swallowed_and_forwarded() {
        let mut h = HookLogic::new();
        let d = h.process(ev(VK_LMENU, true), false);
        assert!(d.swallow);
        assert!(matches!(d.action, Some(HookAction::Key(_))));
        let d = h.process(ev(0x09, true), false); // Tab while Alt held
        assert!(d.swallow);
        assert_eq!(d.action, Some(HookAction::Key(ev(0x09, true))));
        let d = h.process(ev(VK_LWIN, true), false);
        assert!(d.swallow);
        let d = h.process(ev(VK_LWIN, false), false);
        assert!(d.swallow, "Win key-up must be swallowed so Start menu does not open");
    }

    #[test]
    fn ctrl_alt_space_toggles_and_is_not_forwarded() {
        let mut h = HookLogic::new();
        h.process(ev(VK_LCONTROL, true), false);
        h.process(ev(VK_LMENU, true), false);
        let d = h.process(ev(VK_SPACE, true), false);
        assert!(d.swallow);
        assert_eq!(d.action, Some(HookAction::ToggleMacMode));
        // auto-repeat does not re-toggle
        let d = h.process(ev(VK_SPACE, true), false);
        assert!(d.swallow);
        assert_eq!(d.action, None);
        // key-up swallowed, not forwarded
        let d = h.process(ev(VK_SPACE, false), false);
        assert_eq!(d, HookDecision { swallow: true, action: None });
    }

    #[test]
    fn ctrl_alt_esc_is_emergency_release() {
        let mut h = HookLogic::new();
        h.process(ev(VK_RCONTROL, true), false);
        h.process(ev(VK_RMENU, true), false);
        let d = h.process(ev(VK_ESCAPE, true), false);
        assert!(d.swallow);
        assert_eq!(d.action, Some(HookAction::EmergencyRelease));
    }

    #[test]
    fn plain_space_and_esc_are_normal_keys() {
        let mut h = HookLogic::new();
        let d = h.process(ev(VK_SPACE, true), false);
        assert_eq!(d.action, Some(HookAction::Key(ev(VK_SPACE, true))));
        h.process(ev(VK_SPACE, false), false);
        h.process(ev(VK_LCONTROL, true), false); // ctrl only
        let d = h.process(ev(VK_ESCAPE, true), false);
        assert!(matches!(d.action, Some(HookAction::Key(_))));
    }

    #[test]
    fn modifiers_held_at_install_pass_their_key_up_to_windows() {
        let mut h = HookLogic::new();
        h.reset_with_held(&[VK_LCONTROL, VK_LMENU]);
        // the hotkey that got us here can still be detected
        let d = h.process(ev(VK_SPACE, true), false);
        assert_eq!(d.action, Some(HookAction::ToggleMacMode));
        // releasing the preheld modifiers is visible to Windows and not sent to the Host
        let d = h.process(ev(VK_LCONTROL, false), false);
        assert_eq!(d, PASS);
        let d = h.process(ev(VK_LMENU, false), false);
        assert_eq!(d, PASS);
        // a fresh press afterwards is a normal forwarded key again
        let d = h.process(ev(VK_LMENU, true), false);
        assert!(matches!(d.action, Some(HookAction::Key(_))));
    }

    #[test]
    fn injected_events_pass_through() {
        let mut h = HookLogic::new();
        assert_eq!(h.process(ev(0x41, true), true), PASS);
    }
}
