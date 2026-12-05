// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use lavashell_core::view::TextMeasurer;
use lavashell_renderer::text::Shaper;
use lavashell_renderer::{SystemFonts, create_unregistered_fonts};
use lavashell_store::Store;

fn system_fonts() -> SystemFonts {
    let mut store = Store::default();
    lavashell_draw_fonts_fontconfig::register::register(&mut store);
    SystemFonts::registered_in(&store)
}

pub(crate) fn example_shaper() -> Result<Shaper, TestError> {
    let fonts = ExampleFonts::locate()?.register(create_unregistered_fonts(system_fonts()))?;
    Ok(Shaper::new(&fonts)?)
}

#[test]
fn dependency_fonts_decode_and_resolve_variable_weights() -> Result<(), TestError> {
    let mut shaper = example_shaper()?;
    let mut text = shaper.opening();
    for alias in [BODY, DISPLAY, MONO] {
        let style = TextStyle::new(alias, 32.sp(), Color::WHITE);
        let bold = style.clone().weight(FontWeight::BOLD).resolve_unscaled();
        let style = style.resolve_unscaled();
        let normal = text.measure("Variable typography", &style, 1024.dp());
        let bold = text.measure("Variable typography", &bold, 1024.dp());
        assert!(normal.width > Dp::ZERO && normal.height > Dp::ZERO);
        if alias == MONO {
            assert_eq!(
                text.measure("iiii", &style, 1024.dp()).width,
                text.measure("WWWW", &style, 1024.dp()).width
            );
            assert_eq!(
                normal.width, bold.width,
                "monospaced advances must remain constant"
            );
        } else {
            assert_ne!(
                normal.width, bold.width,
                "variable weight must affect {alias} metrics"
            );
        }
    }
    Ok(())
}

#[test]
fn a_run_exits_with_failure_only_when_it_failed() {
    assert_eq!(
        exit_code(Ok::<(), Error>(())),
        std::process::ExitCode::SUCCESS
    );
    assert_eq!(
        exit_code(Err(Error::FontDirectory)),
        std::process::ExitCode::FAILURE
    );
}
