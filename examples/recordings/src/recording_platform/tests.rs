// SPDX-License-Identifier: GPL-3.0-only
use crate::{FrameInterval, RecordedFrame, RecordingPlatform};
use lavashell_core::prelude::{Color, Density, DpExt, Modifier, Ui, constant};
use lavashell_draw::{OutputColorSpace, WorkingImage};
use lavashell_draw_image::{EncodedImage, ImageFileError, LargestImage};
use lavashell_runtime::window::Window;
use lavashell_runtime::{App, RunError, SetupError, run};
use lavashell_test_draw_reference::HostOutputEncoder;
use lavashell_test_platform::{Error, HostScript, PacedLinks, ScriptedSetup, registered_store};

const BLUE: Color = Color::rgb(0x0030_6090);
const BLUE_CODES: [u8; 3] = [0x30, 0x60, 0x90];
const ORDERED_DITHER_IN_CODES: f64 = 1.0;
const SIXTY_HERTZ: FrameInterval = constant!(FrameInterval::per_second(60));
const WINDOW_SIDE: u32 = 100;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Setup(#[from] SetupError),
    #[error(transparent)]
    Run(#[from] RunError<RecordingPlatform>),
    #[error(transparent)]
    Platform(#[from] Error),
    #[error(transparent)]
    RecordedPng(#[from] ImageFileError),
}

type TestResult = Result<(), TestError>;

fn app(compose: impl FnMut(&mut Ui) + 'static) -> Result<App, SetupError> {
    let mut app = App::new().facts(lavashell_test_fixtures::facts());
    app.window(
        Window::new("test", "test.app").size(100.dp(), 100.dp()),
        compose,
    )?;
    Ok(app)
}

fn size_of(frame: &RecordedFrame) -> Result<(u32, u32), ImageFileError> {
    let size = EncodedImage::read(&frame.png)?.size();
    Ok((size.width, size.height))
}

fn decoded(frame: &RecordedFrame) -> Result<WorkingImage, ImageFileError> {
    let png = EncodedImage::read(&frame.png)?;
    png.decode(png.size(), LargestImage { side: WINDOW_SIDE })
}

fn codes_in_the_middle(frame: &RecordedFrame) -> Result<[f64; 3], ImageFileError> {
    let pixels = decoded(frame)?;
    let (x, y) = (pixels.extent().width() / 2, pixels.extent().height() / 2);
    let [red, green, blue, _alpha] = HostOutputEncoder::new(OutputColorSpace::SrgbRgba8)
        .encode_straight_pixel(pixels.pixel(x, y));
    Ok([red, green, blue].map(|encoded| encoded * f64::from(u8::MAX)))
}

fn is_blue(codes: [f64; 3]) -> bool {
    (codes.into_iter().zip(BLUE_CODES))
        .all(|(code, expected)| (code - f64::from(expected)).abs() <= ORDERED_DITHER_IN_CODES)
}

#[test]
fn a_recording_contains_the_pixels_of_the_frame_shown_by_each_window() -> TestResult {
    let app = app(|ui| ui.spacer(100.dp(), 100.dp(), Modifier::new().background(BLUE)))?;
    let script = HostScript::new(Density::ONE).record_until_rest(SIXTY_HERTZ);
    let (ran, frames) = script.serve(|host| {
        run::<RecordingPlatform>(app, registered_store(), |registered| ScriptedSetup {
            host,
            registered,
        })
    });
    ran?;
    let shown: Vec<_> = (frames?.frames().iter())
        .map(|frame| {
            let blue = is_blue(codes_in_the_middle(frame)?);
            Ok((size_of(frame)?, frame.color_space, blue))
        })
        .collect::<Result<_, ImageFileError>>()?;
    assert_eq!(shown, [((100, 100), OutputColorSpace::SrgbRgba8, true)]);
    Ok(())
}

#[test]
fn a_default_pace_records_one_frame_at_the_end_at_the_painted_size() -> TestResult {
    let app = app(|_| {})?;
    let script = HostScript::new(Density::ONE).record_paced(PacedLinks::default());
    let (ran, frames) = script.serve(|host| {
        run::<RecordingPlatform>(app, registered_store(), |registered| ScriptedSetup {
            host,
            registered,
        })
    });
    ran?;
    let sizes: Vec<_> = (frames?.frames().iter())
        .map(size_of)
        .collect::<Result<_, _>>()?;
    assert_eq!(sizes, [(100, 100)]);
    Ok(())
}
