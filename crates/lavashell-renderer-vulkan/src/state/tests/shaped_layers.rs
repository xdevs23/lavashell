// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::prelude::{
    Axis, Corners, Icon, IconPath, Modifier, PlatformFacts, Point, Polygon, SceneBuilder, Segment,
    Shadow, View,
};
use lavashell_core::surface::SurfaceOutline;
use lavashell_core::ui::IconOptions;
use lavashell_core::view::frame_into;
use lavashell_renderer::test_font::{probe_modifier, test_font};
use lavashell_renderer::text::Shaper;
use lavashell_test_fixtures::WithoutFailures;

const WINDOW: Size = Size::new(Dp::new(160.0), Dp::new(120.0));

const fn at(x: f64, y: f64) -> Point {
    Point::new(Dp::new(x), Dp::new(y))
}

static PLUS: Icon = Icon {
    grid: Size::new(Dp::new(24.0), Dp::new(24.0)),
    paths: &[
        IconPath {
            start: at(5.0, 12.0),
            segments: &[Segment::Line(at(19.0, 12.0))],
            closed: false,
            stroke: Some(2.0),
        },
        IconPath {
            start: at(12.0, 5.0),
            segments: &[Segment::Line(at(12.0, 19.0))],
            closed: false,
            stroke: Some(2.0),
        },
    ],
};

fn shaped_window_view() -> Result<View, TestError> {
    let inset = Shadow::new(Color::rgb(0).with_alpha(0.7), 4.dp(), at(2.0, 3.0))?.inset(true);
    Ok(View::new(PlatformFacts::default(), move |ui| {
        let window = Modifier::new()
            .fill_max_width()
            .fill_max_height()
            .background(Color::rgb(0))
            .padding(12.dp());
        ui.layout(Axis::Vertical, window, |ui| {
            ui.scroll(Axis::Horizontal, Modifier::new().fill_max_width(), |ui| {
                ui.text("Scrolled", probe_modifier().color(Color::WHITE));
            });
            let icon = IconOptions {
                size: Some(48.dp()),
                ..IconOptions::default()
            };
            ui.icon(
                &PLUS,
                icon,
                Modifier::new().color(Color::WHITE.with_alpha(0.62)),
            );
            let well = Modifier::new()
                .size(96.dp(), 24.dp())
                .background(Color::rgb(0x0040_4860))
                .shadow(inset, Corners::all(8.dp()));
            ui.layout(Axis::Vertical, well, |_| {});
        });
    }))
}

fn whole_window_outline() -> Result<PathData, TestError> {
    let corners = [
        at(0.0, 0.0),
        at(WINDOW.width.get(), 0.0),
        at(WINDOW.width.get(), WINDOW.height.get()),
        at(0.0, WINDOW.height.get()),
    ];
    let outline = SurfaceOutline::Contours(vec![Polygon::new(corners)?]);
    Ok(lavashell_renderer::outline_path(&outline)?)
}

#[test]
fn a_shaped_window_with_a_scroll_area_draws_its_translucent_icon_and_inset_shadow_like_the_reference()
-> Result<(), TestError> {
    let setup = RendererSetup {
        fonts: test_font()?,
        ..setup()
    };
    let window = scaled_viewport(Viewport::new(WINDOW, Density::ONE));
    let outline = whole_window_outline()?;
    let mut builder = SceneBuilder::default();
    let mut shaper = Shaper::new(&setup.fonts)?;
    let mut view = shaped_window_view()?;
    frame_into(
        &mut view,
        window.viewport,
        &mut shaper.surface(SURFACE),
        &mut builder,
    )
    .without_failures()?;
    let snapshot = builder.snapshot();
    let mut state: RendererState<WorkingCapture> = RendererState::new(
        &HeadlessPresentation::with_surfaces(),
        &registered(),
        &setup,
    )?;
    state.attach(Attach {
        surface: SURFACE,
        window: Arc::new(HeadlessWindow),
        alpha: SurfaceAlpha::Opaque,
        output: OutputRequest::default(),
        hdr_metadata: None,
        control: WorkingCapture::default(),
    })?;
    state.set_outline(SURFACE, Some(outline.clone()))?;
    let surface_state = SurfaceState::default();
    let present = PresentFrame {
        scaled_viewport: window,
        ..frame(1, &surface_state)
    };
    let drawn = state.draw(SURFACE, present, &snapshot)?;
    assert_eq!(drawn.outcome, FrameOutcome::Shown);
    assert_eq!(drawn.draw_failures.total(), 0, "{:?}", drawn.draw_failures);
    let working = (state.retire(SURFACE))
        .and_then(|capture| capture.working)
        .ok_or(TestError::Missing("the working pixels of the drawn frame"))?;
    let reference = ReferenceRequest {
        setup: &setup,
        scaled_viewport: window,
        snapshot: &snapshot,
        streams: &StreamFrames::default(),
        external: ExternalPixels::default(),
        outline: Some(outline),
    }
    .render()?;
    let beyond = pixels_beyond_the_reference(&working, &reference);
    assert!(beyond.is_empty(), "{} pixels: {beyond:?}", beyond.len());
    Ok(())
}
