//! Keys of Windows as keys of egui.

use egui::Key;
use windows::Win32::UI::Input::KeyboardAndMouse as vk;

pub fn key(code: u16) -> Option<Key> {
    Some(match vk::VIRTUAL_KEY(code) {
        vk::VK_DOWN => Key::ArrowDown,
        vk::VK_LEFT => Key::ArrowLeft,
        vk::VK_RIGHT => Key::ArrowRight,
        vk::VK_UP => Key::ArrowUp,
        vk::VK_ESCAPE => Key::Escape,
        vk::VK_TAB => Key::Tab,
        vk::VK_BACK => Key::Backspace,
        vk::VK_RETURN => Key::Enter,
        vk::VK_SPACE => Key::Space,
        vk::VK_INSERT => Key::Insert,
        vk::VK_DELETE => Key::Delete,
        vk::VK_HOME => Key::Home,
        vk::VK_END => Key::End,
        vk::VK_PRIOR => Key::PageUp,
        vk::VK_NEXT => Key::PageDown,
        vk::VK_OEM_PLUS | vk::VK_ADD => Key::Plus,
        vk::VK_OEM_MINUS | vk::VK_SUBTRACT => Key::Minus,
        vk::VK_OEM_COMMA => Key::Comma,
        vk::VK_OEM_PERIOD | vk::VK_DECIMAL => Key::Period,
        vk::VK_DIVIDE => Key::Slash,
        // The key of the comment shortcut: `/` on US keyboards and `#` on German ones.
        vk::VK_OEM_2 => Key::Slash,
        vk::VK_OEM_5 => Key::Backslash,
        vk::VK_OEM_4 => Key::OpenBracket,
        vk::VK_OEM_6 => Key::CloseBracket,
        vk::VK_OEM_1 => Key::Semicolon,
        vk::VK_OEM_7 => Key::Quote,
        vk::VK_OEM_3 => Key::Backtick,
        vk::VK_APPS => Key::Menu,
        vk::VIRTUAL_KEY(code @ 0x30..=0x39) => DIGITS[usize::from(code - 0x30)],
        vk::VIRTUAL_KEY(code @ 0x60..=0x69) => DIGITS[usize::from(code - 0x60)],
        vk::VIRTUAL_KEY(code @ 0x41..=0x5A) => LETTERS[usize::from(code - 0x41)],
        vk::VIRTUAL_KEY(code @ 0x70..=0x7B) => FUNCTIONS[usize::from(code - 0x70)],
        _ => return None,
    })
}

const DIGITS: [Key; 10] = [
    Key::Num0,
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
];

#[rustfmt::skip]
const LETTERS: [Key; 26] = [
    Key::A, Key::B, Key::C, Key::D, Key::E, Key::F, Key::G, Key::H, Key::I, Key::J, Key::K,
    Key::L, Key::M, Key::N, Key::O, Key::P, Key::Q, Key::R, Key::S, Key::T, Key::U, Key::V,
    Key::W, Key::X, Key::Y, Key::Z,
];

#[rustfmt::skip]
const FUNCTIONS: [Key; 12] = [
    Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::F10,
    Key::F11, Key::F12,
];
