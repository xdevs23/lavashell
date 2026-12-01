// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::keyboard::Key;

// https://git.kernel.org/pub/scm/linux/kernel/git/torvalds/linux.git/tree/include/uapi/linux/input-event-codes.h?h=v7.2
pub(crate) fn convert_to_linux_key_code(key: Key) -> Option<u32> {
    match key {
        Key::Escape => Some(1),
        Key::Backspace => Some(14),
        Key::Tab => Some(15),
        Key::Enter => Some(28),
        Key::Space => Some(57),
        Key::F1 => Some(59),
        Key::F2 => Some(60),
        Key::F3 => Some(61),
        Key::F4 => Some(62),
        Key::F5 => Some(63),
        Key::F6 => Some(64),
        Key::F7 => Some(65),
        Key::F8 => Some(66),
        Key::F9 => Some(67),
        Key::F10 => Some(68),
        Key::F11 => Some(87),
        Key::F12 => Some(88),
        Key::Home => Some(102),
        Key::Up => Some(103),
        Key::PageUp => Some(104),
        Key::Left => Some(105),
        Key::Right => Some(106),
        Key::End => Some(107),
        Key::Down => Some(108),
        Key::PageDown => Some(109),
        Key::Insert => Some(110),
        Key::Delete => Some(111),
        Key::Menu => Some(127),
        Key::Character(_) => None,
    }
}
