// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::color::Gamut;
use lavashell_core::constant;
use lavashell_core::output::{OutputProfile, Precision};
use lavashell_core::prelude::Modifier;
use lavashell_core::units::DpExt;
use lavashell_test_fixtures::NoText;

fn spacer_view() -> View {
    View::new(lavashell_test_fixtures::facts(), |ui| {
        ui.spacer(120.dp(), 30.dp(), Modifier::new());
    })
}

#[test]
fn a_window_opens_at_its_requested_size_or_else_at_the_size_its_view_fits()
-> Result<(), surface_records::Error> {
    let mut view = spacer_view();
    let window = Window::new("Title", "org.example.Title");
    let measured = window.spec(&mut view, &mut NoText)?;
    assert_eq!(measured.size, Size::new(120.dp(), 30.dp()));
    let requested = window
        .size(400.dp(), 300.dp())
        .spec(&mut view, &mut NoText)?;
    assert_eq!(requested.size, Size::new(400.dp(), 300.dp()));
    Ok(())
}

const OPENING_WIDTH: PositiveDp = constant!(PositiveDp::try_new(Dp::new(300.0)));
const OPENING_HEIGHT: PositiveDp = constant!(PositiveDp::try_new(Dp::new(200.0)));
const OPENING: OpeningSize = OpeningSize {
    width: OPENING_WIDTH,
    height: OPENING_HEIGHT,
};

fn spacer_measuring(width: Dp, height: Dp, modifier: Modifier) -> View {
    View::new(lavashell_test_fixtures::facts(), move |ui| {
        ui.spacer(width, height, modifier.clone());
    })
}

#[test]
fn a_window_without_a_set_size_opens_at_its_opening_size_along_each_axis_its_view_fills()
-> Result<(), surface_records::Error> {
    let fill_both = Modifier::new().fill_max_width().fill_max_height();
    let mut filling = spacer_measuring(Dp::ZERO, Dp::ZERO, fill_both);
    let mut filling_height =
        spacer_measuring(120.dp(), Dp::ZERO, Modifier::new().fill_max_height());
    let window =
        Window::new("Title", "org.example.Title").opening_size(OPENING_WIDTH, OPENING_HEIGHT);
    assert_eq!(
        window.spec(&mut filling, &mut NoText)?.size,
        Size::new(300.dp(), 200.dp())
    );
    assert_eq!(
        window.spec(&mut filling_height, &mut NoText)?.size,
        Size::new(120.dp(), 200.dp())
    );
    Ok(())
}

#[test]
fn only_a_measured_zero_takes_the_opening_size() -> Result<(), NumberError> {
    let zero_width = OPENING.fill_zero_axes(Size::new(Dp::ZERO, 40.dp()))?;
    assert_eq!(zero_width, Size::new(300.dp(), 40.dp()));
    let measured = Size::new(0.5.dp(), 40.dp());
    assert_eq!(OPENING.fill_zero_axes(measured)?, measured);
    Ok(())
}

#[test]
fn a_measurement_that_is_not_a_size_fails_instead_of_taking_the_opening_size() {
    let invalid = [
        (Dp::new(f64::NAN), NumberError::NotFinite),
        (Dp::new(f64::INFINITY), NumberError::NotFinite),
        (Dp::new(-1.0), NumberError::Negative),
    ];
    for (length, error) in invalid {
        assert_eq!(
            OPENING.fill_zero_axes(Size::new(length, 40.dp())),
            Err(error)
        );
        assert_eq!(
            OPENING.fill_zero_axes(Size::new(40.dp(), length)),
            Err(error)
        );
    }
}

#[test]
fn a_shaped_window_is_transparent_and_draws_its_decorations() -> Result<(), surface_records::Error>
{
    let mut view = spacer_view();
    let window = Window::new("Title", "org.example.Title");
    let plain = window.clone().spec(&mut view, &mut NoText)?;
    let shaped = window
        .shape(WindowShape::new(|_| Vec::new()))
        .spec(&mut view, &mut NoText)?;
    let draws_decorations =
        |spec: &SurfaceSpec| matches!(&spec.role, Role::Window(window) if window.draws_decorations);
    assert!(!plain.appearance.transparent && !draws_decorations(&plain));
    assert!(shaped.appearance.transparent && draws_decorations(&shaped));
    Ok(())
}

#[test]
fn the_spec_carries_every_setting_of_the_window() -> Result<(), surface_records::Error> {
    let output = OutputRequest::new(OutputProfile::Hdr10, Precision::Ten);
    let metadata = HdrMetadata {
        mastering_gamut: Gamut::Rec2020,
        max_luminance: 1000.0,
        min_luminance: 0.01,
        max_content_light_level: 800.0,
        max_frame_average_light_level: 400.0,
    };
    let window = Window::new("Title", "org.example.Title")
        .size(400.dp(), 300.dp())
        .min_size(200.dp(), 100.dp())
        .fullscreen_on(OutputId(1))
        .background_blur(BackgroundBlur::Backdrops)
        .transparent(true)
        .hdr_metadata(metadata)
        .output(output);
    let expected = SurfaceSpec {
        size: Size::new(400.dp(), 300.dp()),
        appearance: SurfaceAppearance {
            transparent: true,
            output,
            hdr_metadata: Some(metadata),
            background_blur: true,
        },
        role: Role::Window(WindowRole {
            title: "Title".into(),
            app_id: "org.example.Title".into(),
            min_size: Some(Size::new(200.dp(), 100.dp())),
            placement: WindowPlacement::Fullscreen {
                output: Some(OutputId(1)),
            },
            draws_decorations: false,
        }),
    };
    assert_eq!(window.spec(&mut spacer_view(), &mut NoText)?, expected);
    Ok(())
}

#[test]
fn a_window_opens_windowed_until_it_asks_for_fullscreen_anywhere_or_on_one_output() {
    let window = Window::new("Title", "org.example.Title");
    assert_eq!(window.placement, WindowPlacement::Windowed);
    let anywhere = window.clone().fullscreen(true);
    assert_eq!(
        anywhere.placement,
        WindowPlacement::Fullscreen { output: None }
    );
    let on_output = anywhere.fullscreen_on(OutputId(2));
    assert_eq!(
        on_output.placement,
        WindowPlacement::Fullscreen {
            output: Some(OutputId(2))
        }
    );
    assert_eq!(
        on_output.fullscreen(false).placement,
        WindowPlacement::Windowed
    );
}
