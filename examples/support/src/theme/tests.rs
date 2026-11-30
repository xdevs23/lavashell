// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::testing::{Shaping, control};

#[test]
fn the_system_choice_follows_the_system_and_the_others_ignore_it() {
    for system in ColorScheme::ALL {
        assert_eq!(ThemeChoice::System.scheme(system), system);
        assert_eq!(ThemeChoice::Light.scheme(system), ColorScheme::Light);
        assert_eq!(ThemeChoice::Dark.scheme(system), ColorScheme::Dark);
    }
}

#[test]
fn the_spelling_of_each_choice_reads_back_as_that_choice_on_the_command_line() {
    for choice in ThemeChoice::ALL {
        assert_eq!(ThemeChoice::from_str(choice.spelling(), false), Ok(choice));
    }
}

#[test]
fn every_switch_button_is_at_least_as_large_as_the_touch_target() -> Result<(), Error> {
    let theme = Theme::new(ThemeChoice::System)?;
    let colors = ThemeSwitchColors {
        ink: Color::WHITE,
        accent: Color::WHITE,
    };
    let mut view = View::new(PlatformFacts::default(), move |ui| theme.switch(ui, colors));
    let viewport = Viewport::new(Size::new(400.dp(), 200.dp()), Density::ONE);
    Shaping::new()?.lay_out(&mut view, viewport)?;
    let minimum = 44.dp();
    for choice in ThemeChoice::ALL {
        let button = control(&view, choice)?;
        assert!(
            button.width >= minimum && button.height >= minimum,
            "{choice:?}: {button:?}"
        );
    }
    Ok(())
}
