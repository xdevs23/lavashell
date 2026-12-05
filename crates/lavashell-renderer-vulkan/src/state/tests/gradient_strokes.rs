// SPDX-License-Identifier: GPL-3.0-only
use super::captured_frames::capturing;
use super::*;
use lavashell_core::prelude::{
    Axis, BorderPlacement, ColorStop, Corners, Gradient, GradientKind, Modifier, PlatformFacts,
    Point, Polygon, SceneBuilder, Shape, Stroke, View,
};
use lavashell_core::view::frame_into;
use lavashell_renderer::text::Shaper;
use lavashell_test_fixtures::WithoutFailures;

const WINDOW: Size = Size::new(Dp::new(160.0), Dp::new(120.0));
const RED: Color = Color::rgb(0x00ff_0000);
const BLUE: Color = Color::rgb(0x0000_00ff);

fn red_to_blue_around(center: Point, radius: Dp) -> Gradient {
    let kind = GradientKind::Radial { center, radius };
    Gradient::new(kind, [ColorStop::new(0.0, RED), ColorStop::new(1.0, BLUE)])
}

fn gradient_strokes_view() -> Result<View, TestError> {
    let triangle = Shape::Contour(Polygon::new([
        Point::new(10.dp(), 10.dp()),
        Point::new(50.dp(), 10.dp()),
        Point::new(30.dp(), 40.dp()),
    ])?);
    let triangle_stroke = Stroke::new(
        red_to_blue_around(Point::new(10.dp(), 10.dp()), 50.dp()),
        3.dp(),
    )?
    .placement(BorderPlacement::Center);
    Ok(View::new(PlatformFacts::default(), move |ui| {
        let window = Modifier::new()
            .fill_max_width()
            .fill_max_height()
            .background(Color::rgb(0))
            .padding(8.dp())
            .gap(8.dp());
        ui.layout(Axis::Vertical, window, |ui| {
            let shine = red_to_blue_around(Point::new(20.dp(), 10.dp()), 90.dp());
            let card = Modifier::new()
                .size(144.dp(), 52.dp())
                .background(Color::rgb(0x0020_2838))
                .border(shine, 4.dp(), Corners::all(14.dp()));
            ui.layout(Axis::Vertical, card, |_| {});
            let triangle = triangle.clone();
            let stroke = triangle_stroke.clone();
            ui.canvas(
                Size::new(60.dp(), 44.dp()),
                Modifier::new(),
                move |drawing| {
                    drawing.stroke(triangle.clone(), stroke.clone());
                },
            );
        });
    }))
}

#[test]
fn radial_gradient_strokes_on_a_rounded_card_and_a_polygon_draw_like_the_reference()
-> Result<(), TestError> {
    let setup = setup();
    let window = scaled_viewport(Viewport::new(WINDOW, Density::ONE));
    let mut builder = SceneBuilder::default();
    let mut shaper = Shaper::new(&setup.fonts)?;
    let mut view = gradient_strokes_view()?;
    frame_into(
        &mut view,
        window.viewport,
        &mut shaper.surface(surface()?),
        &mut builder,
    )
    .without_failures()?;
    let snapshot = builder.snapshot();
    let mut state: RendererState<NoControl> = RendererState::new(
        &HeadlessPresentation::with_surfaces(),
        &registered(),
        &setup,
    )?;
    let captured = capturing(&mut state, &registered())?;
    state.attach(Attach {
        surface: surface()?,
        window: Arc::new(HeadlessWindow),
        alpha: SurfaceAlpha::Opaque,
        output: OutputRequest::default(),
        hdr_metadata: None,
        control: NoControl,
    })?;
    let surface_state = SurfaceState::default();
    let present = PresentFrame {
        scaled_viewport: window,
        ..frame(1, &surface_state)
    };
    let drawn = state.draw(surface()?, present, &snapshot)?;
    assert_eq!(drawn.outcome, FrameOutcome::Shown);
    assert_eq!(drawn.draw_failures.total(), 0, "{:?}", drawn.draw_failures);
    let working = captured.last()?;
    let reference = ReferenceRequest {
        setup: &setup,
        scaled_viewport: window,
        snapshot: &snapshot,
        streams: &StreamFrames::default(),
        external: ExternalPixels::default(),
        outline: None,
    }
    .render()?;
    let [near_red, near_blue] = [(28, 9), (150, 50)].map(|(x, y)| {
        let [red, _green_tells_neither_end, blue] = reference.working.pixel(x, y).color_channels();
        red / (red + blue)
    });
    assert!(near_red > 0.8 && near_blue < 0.2, "{near_red} {near_blue}");
    let beyond = pixels_beyond_the_reference(&working, &reference);
    assert!(beyond.is_empty(), "{} pixels: {beyond:?}", beyond.len());
    Ok(())
}
