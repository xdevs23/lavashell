// SPDX-License-Identifier: GPL-3.0-only
#![cfg(target_arch = "wasm32")]
#![forbid(unsafe_code)]

use lavashell::errors::message_chain;
use lavashell::prelude::*;
use lavashell::{WebPage, install_console_logger, install_panic_hook};
use lavashell_enum_values::enum_with_values;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::wasm_bindgen;
use web_sys::HtmlCanvasElement;

const BODY_FONT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/body.woff2"));
const BODY: &str = "body";
const CANVAS_ID: &str = match option_env!("LAVASHELL_WEB_CANVAS_ID") {
    Some(id) => id,
    None => "lavashell",
};

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum ThemeChoice {
        System,
        Light,
        Dark,
    }

    const ALL;
}

impl ThemeChoice {
    fn scheme(self, system: ColorScheme) -> ColorScheme {
        match self {
            Self::System => system,
            Self::Light => ColorScheme::Light,
            Self::Dark => ColorScheme::Dark,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::System => "Follow system theme",
            Self::Light => "Light theme",
            Self::Dark => "Dark theme",
        }
    }
}

#[derive(Clone, Copy)]
struct CounterPalette {
    background: Color,
    text: Color,
    muted: Color,
    accent: Color,
    on_accent: Color,
}

impl CounterPalette {
    const DARK: Self = Self {
        background: Color::rgb(0x0010_2833),
        text: Color::rgb(0x00f0_f4ed),
        muted: Color::rgb(0x0091_abb1),
        accent: Color::rgb(0x008d_e0d1),
        on_accent: Color::rgb(0x000b_1d28),
    };

    const LIGHT: Self = Self {
        background: Color::rgb(0x00ee_f5f3),
        text: Color::rgb(0x0012_303a),
        muted: Color::rgb(0x0040_606a),
        accent: Color::rgb(0x000b_645d),
        on_accent: Color::rgb(0x00f2_fbf9),
    };

    fn of(scheme: ColorScheme) -> Self {
        scheme.select(Self::DARK, Self::LIGHT)
    }
}

#[derive(Clone, Copy)]
struct CounterIcons {
    plus: &'static Icon,
    system: &'static Icon,
    light: &'static Icon,
    dark: &'static Icon,
}

impl CounterIcons {
    fn of_choice(self, choice: ThemeChoice) -> &'static Icon {
        match choice {
            ThemeChoice::System => self.system,
            ThemeChoice::Light => self.light,
            ThemeChoice::Dark => self.dark,
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum CanvasLookupError {
    #[error("the script runs without a browser window")]
    NoWindow,
    #[error("the browser window has no document")]
    NoDocument,
    #[error("the page has no element with id \"{id}\"")]
    MissingElement { id: &'static str },
    #[error("the element with id \"{id}\" is <{tag}>, not <canvas>")]
    NotACanvas { id: &'static str, tag: String },
}

fn counter(ui: &mut Ui, icons: CounterIcons, theme_choice: &State<ThemeChoice>) {
    let current_choice = theme_choice.get();
    let scheme = current_choice.scheme(ui.local(&COLOR_SCHEME));
    let colors = CounterPalette::of(scheme);
    ui.provide(
        &TEXT_STYLE,
        TextStyle::new(BODY, 14.sp(), colors.text),
        |ui| {
            ui.key("counter", Modifier::new(), |ui| {
                let count = ui.state("count", || 0_u32);
                ui.column(
                    Modifier::new()
                        .gap(24.dp())
                        .align_items(Align::Center)
                        .fill_max_width()
                        .fill_max_height()
                        .background(colors.background)
                        .padding(32.dp()),
                    |ui| {
                        ui.row(Modifier::new().fill_max_width(), |ui| {
                            ui.space(Modifier::new());
                            ui.row(
                                Modifier::new().gap(2.dp()).align_items(Align::Center),
                                |ui| {
                                    for choice in ThemeChoice::ALL {
                                        let selected = choice == current_choice;
                                        ui.icon_button(
                                            icons.of_choice(choice),
                                            IconOptions {
                                                size: Some(16.dp()),
                                                ..IconOptions::default()
                                            },
                                            Modifier::new()
                                                .clip(8.dp())
                                                .tag(choice)
                                                .accessible_name(choice.label())
                                                .selected(selected)
                                                .color(if selected {
                                                    colors.accent
                                                } else {
                                                    colors.muted
                                                })
                                                .background(if selected {
                                                    colors.accent.with_alpha(0.16)
                                                } else {
                                                    Color::TRANSPARENT
                                                })
                                                .padding(14.dp()),
                                            theme_choice.action(move |current| *current = choice),
                                        );
                                    }
                                },
                            );
                        });
                        ui.text(
                            count.get().to_string(),
                            Modifier::new().font_size(48.sp()).color(colors.text),
                        );
                        ui.icon_button(
                            icons.plus,
                            IconOptions {
                                size: Some(24.dp()),
                                ..IconOptions::default()
                            },
                            Modifier::new()
                                .color(colors.on_accent)
                                .clip(24.dp())
                                .background(colors.accent)
                                .padding(12.dp()),
                            count.action(|value| *value += 1),
                        );
                    },
                );
            });
        },
    );
}

fn find_canvas() -> Result<HtmlCanvasElement, CanvasLookupError> {
    let window = web_sys::window().ok_or(CanvasLookupError::NoWindow)?;
    let document = window.document().ok_or(CanvasLookupError::NoDocument)?;
    let element = document
        .get_element_by_id(CANVAS_ID)
        .ok_or(CanvasLookupError::MissingElement { id: CANVAS_ID })?;
    element
        .dyn_into::<HtmlCanvasElement>()
        .map_err(|other| CanvasLookupError::NotACanvas {
            id: CANVAS_ID,
            tag: other.tag_name(),
        })
}

async fn start_app() {
    let canvas = match find_canvas() {
        Ok(canvas) => canvas,
        Err(error) => {
            log::error!("{}", message_chain(error));
            return;
        }
    };
    let page = match WebPage::from_canvas(canvas) {
        Ok(page) => page,
        Err(error) => {
            log::error!("{}", message_chain(error));
            return;
        }
    };
    let icons = match (
        lavashell_lucide::PLUS.icon(),
        lavashell_lucide::MONITOR.icon(),
        lavashell_lucide::SUN.icon(),
        lavashell_lucide::MOON.icon(),
    ) {
        (Ok(plus), Ok(system), Ok(light), Ok(dark)) => CounterIcons {
            plus,
            system,
            light,
            dark,
        },
        (Err(error), _, _, _)
        | (_, Err(error), _, _)
        | (_, _, Err(error), _)
        | (_, _, _, Err(error)) => {
            log::error!("{}", message_chain(error));
            return;
        }
    };
    let theme_choice = State::new(ThemeChoice::System);
    let window = Window::new("Lavashell / Counter", "lavashell.counter");
    let mut app = App::new().fonts(|fonts| fonts.embedded(BODY, BODY_FONT));
    if let Err(error) = app.window(window, move |ui| counter(ui, icons, &theme_choice)) {
        log::error!("{}", message_chain(error));
        return;
    }
    if let Err(error) = lavashell::run(app, page).await {
        log::error!("{}", message_chain(error));
    }
}

#[wasm_bindgen(start)]
pub fn start() {
    install_panic_hook();
    if let Err(error) = install_console_logger(log::LevelFilter::Info) {
        log::debug!("console logger was already installed: {error}");
    }
    wasm_bindgen_futures::spawn_local(start_app());
}
