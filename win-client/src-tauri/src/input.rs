//! Binary `input` DataChannel encoding, `docs/protocol.md` section 9. All integers little-endian.

pub const INPUT_VERSION: u8 = 1;
pub const TYPE_KEY: u8 = 1;
pub const TYPE_MOUSE_MOVE: u8 = 2;
pub const TYPE_MOUSE_BUTTON: u8 = 3;
pub const TYPE_SCROLL: u8 = 4;

pub const KEY_PACKET_LEN: usize = 18;
pub const POINTER_PACKET_LEN: usize = 20;

pub const FLAG_KEY_EXTENDED: u16 = 1 << 0;
pub const FLAG_KEY_REPEAT: u16 = 1 << 1;

pub const MOD_CONTROL: u8 = 1 << 0;
pub const MOD_SHIFT: u8 = 1 << 1;
pub const MOD_OPTION: u8 = 1 << 2;
pub const MOD_COMMAND: u8 = 1 << 3;
pub const MOD_CAPS_LOCK: u8 = 1 << 4;

pub const MAC_KEYCODE_UNKNOWN: u16 = 0xFFFF;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum KeyAction {
    Down = 0,
    Up = 1,
    Repeat = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub action: KeyAction,
    /// Logical modifier bitmask after client-side remap (`MOD_*`).
    pub modifiers: u8,
    pub hid_usage: u16,
    pub win_vk: u16,
    pub win_scancode: u16,
    pub mac_keycode: u16,
    pub extended: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MouseButton {
    Left = 0,
    Right = 1,
    Middle = 2,
    Back = 3,
    Forward = 4,
}

impl MouseButton {
    pub fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::Left,
            1 => Self::Right,
            2 => Self::Middle,
            3 => Self::Back,
            4 => Self::Forward,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ButtonAction {
    Down = 0,
    Up = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ScrollUnit {
    Line = 0,
    Pixel = 1,
}

/// Stateful encoder: owns the per-channel increasing `seq` (uint32, wraps).
#[derive(Debug, Default)]
pub struct InputEncoder {
    seq: u32,
}

fn clamp01(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

impl InputEncoder {
    pub fn new() -> Self {
        Self { seq: 0 }
    }

    /// Seq that will be used by the next packet.
    pub fn peek_seq(&self) -> u32 {
        self.seq
    }

    fn header(&mut self, ty: u8, flags: u16, total_len: usize) -> Vec<u8> {
        let mut b = Vec::with_capacity(total_len);
        b.push(INPUT_VERSION);
        b.push(ty);
        b.extend_from_slice(&flags.to_le_bytes());
        b.extend_from_slice(&self.seq.to_le_bytes());
        self.seq = self.seq.wrapping_add(1);
        b
    }

    /// 18-byte `key` packet (type 1).
    pub fn key(&mut self, ev: &KeyEvent) -> Vec<u8> {
        let mut flags = 0u16;
        if ev.extended {
            flags |= FLAG_KEY_EXTENDED;
        }
        if ev.action == KeyAction::Repeat {
            flags |= FLAG_KEY_REPEAT;
        }
        let mut b = self.header(TYPE_KEY, flags, KEY_PACKET_LEN);
        b.push(ev.action as u8);
        b.push(ev.modifiers);
        b.extend_from_slice(&ev.hid_usage.to_le_bytes());
        b.extend_from_slice(&ev.win_vk.to_le_bytes());
        b.extend_from_slice(&ev.win_scancode.to_le_bytes());
        b.extend_from_slice(&ev.mac_keycode.to_le_bytes());
        debug_assert_eq!(b.len(), KEY_PACKET_LEN);
        b
    }

    /// 20-byte absolute `mouse_move` (mode 0). `x`/`y` normalised to 0.0..=1.0.
    pub fn mouse_move_abs(&mut self, buttons: u16, x: f32, y: f32) -> Vec<u8> {
        let mut b = self.header(TYPE_MOUSE_MOVE, 0, POINTER_PACKET_LEN);
        b.push(0); // mode = absolute
        b.push(0); // reserved
        b.extend_from_slice(&buttons.to_le_bytes());
        b.extend_from_slice(&clamp01(x).to_le_bytes());
        b.extend_from_slice(&clamp01(y).to_le_bytes());
        debug_assert_eq!(b.len(), POINTER_PACKET_LEN);
        b
    }

    /// 20-byte relative `mouse_move` (mode 1). `dx`/`dy` are int32 pixel deltas.
    pub fn mouse_move_rel(&mut self, buttons: u16, dx: i32, dy: i32) -> Vec<u8> {
        let mut b = self.header(TYPE_MOUSE_MOVE, 0, POINTER_PACKET_LEN);
        b.push(1); // mode = relative
        b.push(0);
        b.extend_from_slice(&buttons.to_le_bytes());
        b.extend_from_slice(&dx.to_le_bytes());
        b.extend_from_slice(&dy.to_le_bytes());
        debug_assert_eq!(b.len(), POINTER_PACKET_LEN);
        b
    }

    /// 20-byte `mouse_button` (type 3) with normalised absolute position.
    pub fn mouse_button(
        &mut self,
        button: MouseButton,
        action: ButtonAction,
        clicks: u8,
        x: f32,
        y: f32,
    ) -> Vec<u8> {
        let mut b = self.header(TYPE_MOUSE_BUTTON, 0, POINTER_PACKET_LEN);
        b.push(button as u8);
        b.push(action as u8);
        b.push(clicks.max(1));
        b.push(0);
        b.extend_from_slice(&clamp01(x).to_le_bytes());
        b.extend_from_slice(&clamp01(y).to_le_bytes());
        debug_assert_eq!(b.len(), POINTER_PACKET_LEN);
        b
    }

    /// 20-byte `scroll` (type 4). `natural` sets bit 0 of the scroll flags byte (client already inverted).
    pub fn scroll(&mut self, unit: ScrollUnit, natural: bool, dx: f32, dy: f32) -> Vec<u8> {
        let mut b = self.header(TYPE_SCROLL, 0, POINTER_PACKET_LEN);
        b.push(unit as u8);
        b.push(if natural { 1 } else { 0 });
        b.extend_from_slice(&[0, 0]); // reserved
        b.extend_from_slice(&dx.to_le_bytes());
        b.extend_from_slice(&dy.to_le_bytes());
        debug_assert_eq!(b.len(), POINTER_PACKET_LEN);
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16le(b: &[u8], o: usize) -> u16 {
        u16::from_le_bytes([b[o], b[o + 1]])
    }
    fn u32le(b: &[u8], o: usize) -> u32 {
        u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
    }
    fn f32le(b: &[u8], o: usize) -> f32 {
        f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
    }

    #[test]
    fn key_packet_layout() {
        let mut enc = InputEncoder::new();
        let ev = KeyEvent {
            action: KeyAction::Down,
            modifiers: MOD_COMMAND | MOD_SHIFT,
            hid_usage: 0x04,
            win_vk: 0x41,
            win_scancode: 0x1E,
            mac_keycode: MAC_KEYCODE_UNKNOWN,
            extended: false,
        };
        let p = enc.key(&ev);
        assert_eq!(p.len(), 18);
        assert_eq!(p[0], 1); // version
        assert_eq!(p[1], 1); // type key
        assert_eq!(u16le(&p, 2), 0); // flags
        assert_eq!(u32le(&p, 4), 0); // seq
        assert_eq!(p[8], 0); // action down
        assert_eq!(p[9], 0b1010); // modifiers Command|Shift
        assert_eq!(u16le(&p, 10), 0x04);
        assert_eq!(u16le(&p, 12), 0x41);
        assert_eq!(u16le(&p, 14), 0x1E);
        assert_eq!(u16le(&p, 16), 0xFFFF);
        // seq increments
        let p2 = enc.key(&KeyEvent { action: KeyAction::Up, extended: true, ..ev });
        assert_eq!(u32le(&p2, 4), 1);
        assert_eq!(p2[8], 1);
        assert_eq!(u16le(&p2, 2), FLAG_KEY_EXTENDED);
    }

    #[test]
    fn key_repeat_sets_flag_bit1_and_action_2() {
        let mut enc = InputEncoder::new();
        let p = enc.key(&KeyEvent {
            action: KeyAction::Repeat,
            modifiers: 0,
            hid_usage: 0x2C,
            win_vk: 0x20,
            win_scancode: 0x39,
            mac_keycode: MAC_KEYCODE_UNKNOWN,
            extended: true,
        });
        assert_eq!(p[8], 2);
        assert_eq!(u16le(&p, 2), FLAG_KEY_EXTENDED | FLAG_KEY_REPEAT);
    }

    #[test]
    fn mouse_move_absolute_layout() {
        let mut enc = InputEncoder::new();
        let p = enc.mouse_move_abs(0b101, 0.25, 0.75);
        assert_eq!(p.len(), 20);
        assert_eq!((p[0], p[1]), (1, 2));
        assert_eq!(p[8], 0); // absolute
        assert_eq!(p[9], 0);
        assert_eq!(u16le(&p, 10), 0b101);
        assert_eq!(f32le(&p, 12), 0.25);
        assert_eq!(f32le(&p, 16), 0.75);
    }

    #[test]
    fn mouse_move_clamps_and_handles_nan() {
        let mut enc = InputEncoder::new();
        let p = enc.mouse_move_abs(0, -1.0, 2.0);
        assert_eq!(f32le(&p, 12), 0.0);
        assert_eq!(f32le(&p, 16), 1.0);
        let p = enc.mouse_move_abs(0, f32::NAN, 0.5);
        assert_eq!(f32le(&p, 12), 0.0);
    }

    #[test]
    fn mouse_move_relative_layout() {
        let mut enc = InputEncoder::new();
        let p = enc.mouse_move_rel(1, -5, 12);
        assert_eq!(p.len(), 20);
        assert_eq!(p[8], 1); // relative
        assert_eq!(i32::from_le_bytes(p[12..16].try_into().unwrap()), -5);
        assert_eq!(i32::from_le_bytes(p[16..20].try_into().unwrap()), 12);
    }

    #[test]
    fn mouse_button_layout() {
        let mut enc = InputEncoder::new();
        let p = enc.mouse_button(MouseButton::Right, ButtonAction::Up, 2, 0.5, 1.0);
        assert_eq!(p.len(), 20);
        assert_eq!((p[0], p[1]), (1, 3));
        assert_eq!(p[8], 1); // right
        assert_eq!(p[9], 1); // up
        assert_eq!(p[10], 2); // clicks
        assert_eq!(p[11], 0);
        assert_eq!(f32le(&p, 12), 0.5);
        assert_eq!(f32le(&p, 16), 1.0);
        // clicks floor at 1
        let p = enc.mouse_button(MouseButton::Left, ButtonAction::Down, 0, 0.0, 0.0);
        assert_eq!(p[10], 1);
    }

    #[test]
    fn scroll_layout() {
        let mut enc = InputEncoder::new();
        let p = enc.scroll(ScrollUnit::Pixel, true, 1.5, -3.0);
        assert_eq!(p.len(), 20);
        assert_eq!((p[0], p[1]), (1, 4));
        assert_eq!(p[8], 1); // pixel
        assert_eq!(p[9], 1); // natural flag
        assert_eq!(u16le(&p, 10), 0);
        assert_eq!(f32le(&p, 12), 1.5);
        assert_eq!(f32le(&p, 16), -3.0);
    }

    #[test]
    fn seq_wraps_at_u32_max() {
        let mut enc = InputEncoder { seq: u32::MAX };
        let a = enc.mouse_move_abs(0, 0.0, 0.0);
        let b = enc.mouse_move_abs(0, 0.0, 0.0);
        assert_eq!(u32le(&a, 4), u32::MAX);
        assert_eq!(u32le(&b, 4), 0);
    }
}
