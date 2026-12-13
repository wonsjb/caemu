use caemu::bus::{Bus, Signal};
use caemu::component::{Component, InBus, Out};
use caemu::delay::Delay;
use caemu_macro::comp;
use sdl2::keyboard::Keycode;

use std::cell::RefCell;
use std::rc::Rc;

/// Authentic Thomson MO5 scancodes (written shifted into bits 6..1 of PIA Port B $A7C1).
/// `idx = scancode >> 1` addresses `pressed[0..64]`.
pub mod scancode {
    pub const KEY_N: usize = 0x00;
    pub const KEY_EFF: usize = 0x02;
    pub const KEY_J: usize = 0x04;
    pub const KEY_H: usize = 0x06;
    pub const KEY_U: usize = 0x08;
    pub const KEY_Y: usize = 0x0A;
    pub const KEY_7: usize = 0x0C;
    pub const KEY_6: usize = 0x0E;
    pub const KEY_COMMA: usize = 0x10;
    pub const KEY_INS: usize = 0x12;
    pub const KEY_K: usize = 0x14;
    pub const KEY_G: usize = 0x16;
    pub const KEY_I: usize = 0x18;
    pub const KEY_T: usize = 0x1A;
    pub const KEY_8: usize = 0x1C;
    pub const KEY_5: usize = 0x1E;
    pub const KEY_DOT: usize = 0x20;
    pub const KEY_HOME: usize = 0x22;
    pub const KEY_L: usize = 0x24;
    pub const KEY_F: usize = 0x26;
    pub const KEY_O: usize = 0x28;
    pub const KEY_R: usize = 0x2A;
    pub const KEY_9: usize = 0x2C;
    pub const KEY_4: usize = 0x2E;
    pub const KEY_AT: usize = 0x30;
    pub const KEY_RIGHT: usize = 0x32;
    pub const KEY_M: usize = 0x34;
    pub const KEY_D: usize = 0x36;
    pub const KEY_P: usize = 0x38;
    pub const KEY_E: usize = 0x3A;
    pub const KEY_0: usize = 0x3C;
    pub const KEY_3: usize = 0x3E;
    pub const KEY_SPACE: usize = 0x40;
    pub const KEY_DOWN: usize = 0x42;
    pub const KEY_B: usize = 0x44;
    pub const KEY_S: usize = 0x46;
    pub const KEY_SLASH: usize = 0x48;
    pub const KEY_Z: usize = 0x4A;
    pub const KEY_MINUS: usize = 0x4C;
    pub const KEY_2: usize = 0x4E;
    pub const KEY_X: usize = 0x50;
    pub const KEY_LEFT: usize = 0x52;
    pub const KEY_V: usize = 0x54;
    pub const KEY_Q: usize = 0x56;
    pub const KEY_STAR: usize = 0x58;
    pub const KEY_A: usize = 0x5A;
    pub const KEY_PLUS: usize = 0x5C;
    pub const KEY_1: usize = 0x5E;
    pub const KEY_W: usize = 0x60;
    pub const KEY_UP: usize = 0x62;
    pub const KEY_C: usize = 0x64;
    pub const KEY_RAZ: usize = 0x66;
    pub const KEY_ENTER: usize = 0x68;
    pub const KEY_CNT: usize = 0x6A;
    pub const KEY_ACC: usize = 0x6C;
    pub const KEY_STOP: usize = 0x6E;
    pub const KEY_SHIFT: usize = 0x70;
    pub const KEY_BASIC: usize = 0x72;
}

pub struct KeyboardState {
    pub pressed: [bool; 64],
    pub last_out: Option<Signal>,
}

impl KeyboardState {
    fn new() -> Self {
        Self {
            pressed: [false; 64],
            last_out: None,
        }
    }

    pub fn set_scancode(&mut self, scancode: usize, down: bool) {
        let idx = (scancode >> 1) & 0x3F;
        self.pressed[idx] = down;
    }
}

/// Thomson MO5 58-key keyboard matrix wired to PIA PB1..PB6 (address) and PB7 (active-low sense)
#[comp]
pub struct MO5Keyboard {
    addr: In<1, 2, 3, 4, 5, 6>,
    key_out: Out<7>,

    pub state: KeyboardState,
}

impl Component for MO5Keyboard {
    fn eval(&mut self) -> Delay {
        let idx = (self.addr.get_u8() as usize) & 0x3F;
        let sig = if self.state.pressed[idx] {
            Signal::ZERO
        } else {
            Signal::ONE
        };
        if self.state.last_out != Some(sig) {
            self.state.last_out = Some(sig);
            self.key_out.set(sig);
        }
        Delay::from_nanos(15)
    }

    fn is_source(&self) -> bool {
        true
    }
}

/// Map an SDL2 keycode to a Thomson MO5 scancode (0x00..=0x72 even).
pub fn sdl_keycode_to_mo5_scancode(code: Keycode) -> Option<usize> {
    use scancode::*;
    match code {
        Keycode::A => Some(KEY_A),
        Keycode::B => Some(KEY_B),
        Keycode::C => Some(KEY_C),
        Keycode::D => Some(KEY_D),
        Keycode::E => Some(KEY_E),
        Keycode::F => Some(KEY_F),
        Keycode::G => Some(KEY_G),
        Keycode::H => Some(KEY_H),
        Keycode::I => Some(KEY_I),
        Keycode::J => Some(KEY_J),
        Keycode::K => Some(KEY_K),
        Keycode::L => Some(KEY_L),
        Keycode::M => Some(KEY_M),
        Keycode::N => Some(KEY_N),
        Keycode::O => Some(KEY_O),
        Keycode::P => Some(KEY_P),
        Keycode::Q => Some(KEY_Q),
        Keycode::R => Some(KEY_R),
        Keycode::S => Some(KEY_S),
        Keycode::T => Some(KEY_T),
        Keycode::U => Some(KEY_U),
        Keycode::V => Some(KEY_V),
        Keycode::W => Some(KEY_W),
        Keycode::X => Some(KEY_X),
        Keycode::Y => Some(KEY_Y),
        Keycode::Z => Some(KEY_Z),

        Keycode::Num0 | Keycode::Kp0 => Some(KEY_0),
        Keycode::Num1 | Keycode::Kp1 => Some(KEY_1),
        Keycode::Num2 | Keycode::Kp2 => Some(KEY_2),
        Keycode::Num3 | Keycode::Kp3 => Some(KEY_3),
        Keycode::Num4 | Keycode::Kp4 => Some(KEY_4),
        Keycode::Num5 | Keycode::Kp5 => Some(KEY_5),
        Keycode::Num6 | Keycode::Kp6 => Some(KEY_6),
        Keycode::Num7 | Keycode::Kp7 => Some(KEY_7),
        Keycode::Num8 | Keycode::Kp8 => Some(KEY_8),
        Keycode::Num9 | Keycode::Kp9 => Some(KEY_9),

        Keycode::Space => Some(KEY_SPACE),
        Keycode::Return | Keycode::KpEnter => Some(KEY_ENTER),
        Keycode::Backspace => Some(KEY_EFF),
        Keycode::Insert => Some(KEY_INS),
        Keycode::Home => Some(KEY_HOME),
        Keycode::Delete => Some(KEY_RAZ),
        Keycode::Escape => Some(KEY_STOP),
        Keycode::LShift | Keycode::RShift => Some(KEY_SHIFT),
        Keycode::LCtrl | Keycode::RCtrl => Some(KEY_CNT),
        Keycode::LAlt | Keycode::RAlt => Some(KEY_BASIC),
        Keycode::Tab => Some(KEY_ACC),
        Keycode::Left => Some(KEY_LEFT),
        Keycode::Right => Some(KEY_RIGHT),
        Keycode::Up => Some(KEY_UP),
        Keycode::Down => Some(KEY_DOWN),
        Keycode::Comma => Some(KEY_COMMA),
        Keycode::Period => Some(KEY_DOT),
        Keycode::Slash | Keycode::KpDivide => Some(KEY_SLASH),
        Keycode::Minus | Keycode::KpMinus => Some(KEY_MINUS),
        Keycode::Equals | Keycode::KpPlus => Some(KEY_PLUS),
        Keycode::Asterisk | Keycode::KpMultiply => Some(KEY_STAR),
        Keycode::At | Keycode::LeftBracket => Some(KEY_AT),
        _ => None,
    }
}
