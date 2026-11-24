// SPDX-License-Identifier: GPL-3.0-only
use crate::Error;
use crate::{CopyKey, copy};
use lavashell::keyboard::{
    Dock, Keyboard, KeyboardIcons, KeyboardSettings, KeyboardText, Layout, Placement,
    ShippedLayouts, Side, Target,
};
use lavashell::prelude::*;
use lavashell_example_support::{HARBOR_LIGHTS, Theme, ThemeChoice, UNDERTOW, icon, lucide};

pub const PANEL_HEIGHT: NonNegativeDp = constant!(NonNegativeDp::try_new(Dp::new(350.0)));

#[must_use]
pub fn docked(side: Side) -> Placement {
    Placement::Docked(Dock {
        side,
        width: constant!(NonNegativeDp::try_new(Dp::new(640.0))),
        margin: constant!(NonNegativeDp::try_new(Dp::new(12.0))),
    })
}

const DOCK_SCALE: f64 = 0.8;
const UNDOCK_SCALE: f64 = 1.25;

fn placement_after(scale: f64) -> Option<Placement> {
    if scale <= DOCK_SCALE {
        Some(docked(Side::Left))
    } else if scale >= UNDOCK_SCALE {
        Some(Placement::FullWidth)
    } else {
        None
    }
}

fn words() -> KeyboardText {
    let word = |key| copy(key).to_owned();
    KeyboardText {
        keyboard: word(CopyKey::KeyboardPanel),
        layouts: word(CopyKey::KeyboardLayouts),
        more_letters: word(CopyKey::MoreLetters),
        search: word(CopyKey::ActionSearch),
        done: word(CopyKey::ActionDone),
        next: word(CopyKey::ActionNext),
        go: word(CopyKey::ActionGo),
        send: word(CopyKey::ActionSend),
        enter: word(CopyKey::ActionEnter),
        symbols_label: word(CopyKey::SymbolsLabel),
        letters_label: word(CopyKey::LettersLabel),
        more_symbols_label: word(CopyKey::MoreSymbolsLabel),
        symbols: word(CopyKey::Symbols),
        letters: word(CopyKey::Letters),
        more_symbols: word(CopyKey::MoreSymbols),
        shift: word(CopyKey::Shift),
        delete: word(CopyKey::Delete),
        globe: word(CopyKey::Globe),
        hide: word(CopyKey::Hide),
        space: word(CopyKey::Space),
    }
}

pub struct Track {
    pub title: &'static str,
    pub artist: &'static str,
    pub length: &'static str,
    pub hue: f64,
}

pub static TRACKS: [Track; 4] = [
    Track {
        title: "Glasshouse (Live at the Harbour Sessions, Extended)",
        artist: "Mara Vale",
        length: "9:12",
        hue: 25.0,
    },
    Track {
        title: "Glasshouse",
        artist: "Mara Vale",
        length: "4:18",
        hue: 40.0,
    },
    Track {
        title: HARBOR_LIGHTS.title,
        artist: HARBOR_LIGHTS.artist,
        length: "3:55",
        hue: HARBOR_LIGHTS.hue,
    },
    Track {
        title: UNDERTOW.title,
        artist: UNDERTOW.artist,
        length: "5:02",
        hue: UNDERTOW.hue,
    },
];

#[derive(Clone, Copy)]
pub struct SceneIcons {
    pub back: &'static Icon,
    pub search: &'static Icon,
    pub clear: &'static Icon,
    pub launcher: &'static Icon,
    pub music: &'static Icon,
    pub navigation: &'static Icon,
    pub signal: &'static Icon,
    pub battery: &'static Icon,
}

impl SceneIcons {
    fn decode() -> Result<Self, Error> {
        Ok(Self {
            back: icon(&lucide::ARROW_LEFT)?,
            search: icon(&lucide::SEARCH)?,
            clear: icon(&lucide::X)?,
            launcher: icon(&lucide::GRIP)?,
            music: icon(&lucide::MUSIC)?,
            navigation: icon(&lucide::NAVIGATION)?,
            signal: icon(&lucide::SIGNAL)?,
            battery: icon(&lucide::BATTERY_MEDIUM)?,
        })
    }
}

fn keyboard_icons() -> Result<KeyboardIcons, Error> {
    Ok(KeyboardIcons {
        search: icon(&lucide::SEARCH)?,
        done: icon(&lucide::CHECK)?,
        next: icon(&lucide::ARROW_RIGHT_TO_LINE)?,
        go: icon(&lucide::ARROW_RIGHT)?,
        send: icon(&lucide::SEND)?,
        enter: icon(&lucide::CORNER_DOWN_LEFT)?,
        shift: icon(&lucide::ARROW_BIG_UP)?,
        caps_lock: icon(&lucide::ARROW_BIG_UP_DASH)?,
        delete: icon(&lucide::DELETE)?,
        globe: icon(&lucide::GLOBE)?,
        hide: icon(&lucide::KEYBOARD_OFF)?,
        active_layout: icon(&lucide::CHECK)?,
    })
}

#[derive(Clone)]
pub struct Demo {
    pub query: State<String>,
    pub action: State<TextAction>,
    pub theme: Theme,
    pub settings: State<KeyboardSettings>,
    pub layout: State<&'static Layout>,
    pub placement: State<Placement>,
    pub keyboard: Keyboard,
    pub icons: SceneIcons,
}

impl Demo {
    pub fn new(theme: ThemeChoice) -> Result<Self, Error> {
        let settings = State::new(KeyboardSettings {
            layouts: vec![
                ShippedLayouts::EN_QWERTY,
                ShippedLayouts::DE_QWERTZ,
                ShippedLayouts::PT_QWERTY,
            ],
            text: words(),
            icons: keyboard_icons()?,
            panel_height: PANEL_HEIGHT,
        });
        let (layout, placement) = (
            State::new(ShippedLayouts::EN_QWERTY),
            State::new(Placement::FullWidth),
        );
        let keyboard = Keyboard::new(Target::View, &settings, layout.clone(), placement.clone())
            .map_err(Error::Keyboard)?;
        let docking = placement.clone();
        keyboard.set_on_transform(move |input| {
            if input.phase == DragPhase::Ended
                && let Some(after) = placement_after(input.scale)
            {
                docking.set(after);
            }
        });
        Ok(Self {
            query: State::new(String::new()),
            action: State::new(TextAction::Search),
            theme: Theme::new(theme)?,
            settings,
            layout,
            placement,
            keyboard,
            icons: SceneIcons::decode()?,
        })
    }

    #[must_use]
    pub fn route(&self, input: InputEvent) -> Option<InputEvent> {
        match input {
            InputEvent::Key { key, .. } if self.keyboard.navigate(key) => None,
            input => Some(input),
        }
    }
}
