// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::keyboard::{Key, Shortcut};

pub(super) const BROWSER_SHORTCUTS: [Shortcut; 21] = [
    Shortcut::control(Key::Character('t')),
    Shortcut::control(Key::Character('t')).shift(),
    Shortcut::control(Key::Character('w')),
    Shortcut::control(Key::Character('w')).shift(),
    Shortcut::control(Key::Character('n')),
    Shortcut::control(Key::Character('n')).shift(),
    Shortcut::control(Key::Character('r')),
    Shortcut::control(Key::Character('r')).shift(),
    Shortcut::control(Key::Character('i')).shift(),
    Shortcut::control(Key::Character('j')).shift(),
    Shortcut::control(Key::Tab),
    Shortcut::control(Key::Tab).shift(),
    Shortcut::control(Key::PageUp),
    Shortcut::control(Key::PageDown),
    Shortcut::control(Key::Character('c')),
    Shortcut::control(Key::Character('x')),
    Shortcut::control(Key::Character('v')),
    Shortcut::control(Key::Character('v')).shift(),
    Shortcut::key(Key::F5),
    Shortcut::key(Key::F11),
    Shortcut::key(Key::F12),
];
