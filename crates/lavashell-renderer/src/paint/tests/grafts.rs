// SPDX-License-Identifier: GPL-3.0-only
use super::{Screen, register_glass};
use crate::test_error::TestError;
use lavashell_core::prelude::*;
use lavashell_core::scene::tree::{NamespaceId, NamespaceIds};
use lavashell_core::view::{GraftInbox, GraftInput, frame_into};
use lavashell_draw::WorkingPixel;
use lavashell_test_fixtures::{NoText, WithoutFailures, facts};
use std::rc::Rc;

const WIDTH_PX: u32 = 180;
const HEIGHT_PX: u32 = 110;
const GRAFT_BOX: Rect = Rect::new(Dp::new(40.0), Dp::new(40.0), Dp::new(640.0), Dp::new(360.0));
const PIXELS_PER_DP: f64 = 0.25;
const NAVY: Color = Color::rgb(0x0020_3050);
const ORANGE: Color = Color::rgb(0x00f0_8020);
const GREEN: Color = Color::rgb(0x0030_c060);
const BLUE: Color = Color::rgb(0x0020_60f0);
const RED: Color = Color::rgb(0x00ff_0000);
const STRIPE: Color = Color::rgb(0x00e0_e0e0);

fn window() -> Size {
    let length = |pixels: u32| Dp::new(f64::from(pixels) / PIXELS_PER_DP);
    Size::new(length(WIDTH_PX), length(HEIGHT_PX))
}

fn stripes(drawing: &mut Drawing<'_>) {
    let stripe = Dp::new(20.0);
    let mut x = Dp::ZERO;
    while x < window().width {
        drawing.fill(Rect::new(x, Dp::ZERO, stripe, window().height), STRIPE);
        x += stripe * 2.0;
    }
}

fn card(ui: &mut Ui) {
    let frame = Modifier::new()
        .size(GRAFT_BOX.width, GRAFT_BOX.height)
        .background(NAVY)
        .padding(24.dp());
    ui.layout(Axis::Vertical, frame, |ui| {
        let rounded = (Modifier::new().background(ORANGE))
            .clip(Corners::all(16.dp()))
            .opacity(0.7);
        ui.spacer(200.dp(), 120.dp(), rounded);
        let moved = (Modifier::new().background(GREEN))
            .offset(40.dp(), 8.dp())
            .visual_scale(constant!(Positive::try_new(1.5)));
        ui.spacer(160.dp(), 60.dp(), moved);
        let clipped = Modifier::new()
            .size(300.dp(), 100.dp())
            .clip(Corners::all(24.dp()));
        ui.layout(Arrangement::Overlay, clipped, |ui| {
            let inner = Modifier::new()
                .background(BLUE)
                .offset((-30).dp(), (-20).dp());
            ui.spacer(400.dp(), 200.dp(), inner);
        });
    });
}

fn everywhere(ui: &mut Ui) {
    ui.canvas(GRAFT_BOX.size(), Modifier::new(), |drawing| {
        let beyond = Rect::new((-100).dp(), (-100).dp(), 2000.dp(), 2000.dp());
        drawing.fill(beyond, RED);
    });
}

fn host(glass: Option<Backdrop>, shown: impl Fn(&mut Ui) + 'static) -> View {
    View::new(facts(), move |ui| {
        let whole = Modifier::new().size(window().width, window().height);
        ui.layout(Arrangement::Overlay, whole, |ui| {
            ui.canvas(window(), Modifier::new(), stripes);
            let placed = Modifier::new().padding(GRAFT_BOX.x);
            ui.layout(Arrangement::Overlay, placed, |ui| shown(ui));
            if let Some(glass) = &glass {
                let lens = (Modifier::new().offset(520.dp(), 300.dp()))
                    .backdrop(*glass, Corners::all(24.dp()));
                ui.spacer(180.dp(), 120.dp(), lens);
            }
        });
    })
}

fn painted(snapshot: &SceneSnapshot) -> Result<Screen, TestError> {
    let to_output = Affine::scale(PIXELS_PER_DP, PIXELS_PER_DP);
    let mut screen = Screen::registered(WIDTH_PX, HEIGHT_PX, to_output, |registered| {
        register_glass(registered);
        Ok(())
    })?;
    screen.paint_snapshot(snapshot, Some(Rect::from_size(window())))?;
    Ok(screen)
}

fn composed_locally(glass: Option<Backdrop>, content: fn(&mut Ui)) -> Result<Screen, TestError> {
    let clipped = Modifier::new().clip(Corners::default());
    let mut view = host(glass, move |ui| {
        ui.layout(Arrangement::Overlay, clipped.clone(), content);
    });
    let mut builder = SceneBuilder::default();
    let viewport = Viewport::new(window(), Density::ONE);
    frame_into(&mut view, viewport, &mut NoText, &mut builder).without_failures()?;
    painted(&builder.snapshot())
}

fn grafted(glass: Option<Backdrop>, content: Option<fn(&mut Ui)>) -> Result<Screen, TestError> {
    let mut builder = SceneBuilder::default();
    let namespace = NamespaceIds::default().next_id()?;
    builder.create_namespace(namespace)?;
    let mut view = host(glass, graft_of(namespace));
    let viewport = Viewport::new(window(), Density::ONE);
    frame_into(&mut view, viewport, &mut NoText, &mut builder).without_failures()?;
    if let Some(content) = content {
        let mut guest = View::new(facts(), content);
        let viewport = Viewport::new(GRAFT_BOX.size(), Density::ONE);
        let mut sink = builder.grafted(namespace)?;
        frame_into(&mut guest, viewport, &mut NoText, &mut sink).without_failures()?;
    }
    painted(&builder.snapshot())
}

fn graft_of(namespace: NamespaceId) -> impl Fn(&mut Ui) + 'static {
    let input: Rc<dyn GraftInput> = Rc::new(GraftInbox::default());
    move |ui| {
        ui.graft(
            namespace,
            GRAFT_BOX.size(),
            Rc::clone(&input),
            Modifier::new(),
        );
    }
}

fn glass() -> Result<Backdrop, TestError> {
    Ok(Backdrop::blur(6.dp())?)
}

#[test]
fn a_view_grafted_into_a_box_paints_like_the_same_view_composed_there() -> Result<(), TestError> {
    for glass in [None, Some(glass()?)] {
        let local = composed_locally(glass, card)?;
        let grafted_card = grafted(glass, Some(card))?;
        assert_eq!(local.pixels(), grafted_card.pixels());
        let empty = grafted(glass, None)?;
        assert_ne!(empty.pixels(), grafted_card.pixels());
    }
    Ok(())
}

fn inside_graft_box(x: u32, y: u32) -> bool {
    let (left, top) = (GRAFT_BOX.x.get(), GRAFT_BOX.y.get());
    let (right, bottom) = (left + GRAFT_BOX.width.get(), top + GRAFT_BOX.height.get());
    let (x, y) = (
        (f64::from(x) + 0.5) / PIXELS_PER_DP,
        (f64::from(y) + 0.5) / PIXELS_PER_DP,
    );
    (left..right).contains(&x) && (top..bottom).contains(&y)
}

#[test]
fn a_grafted_view_painting_beyond_its_box_shows_only_inside_the_box() -> Result<(), TestError> {
    let spilling = grafted(None, Some(everywhere))?;
    let empty = grafted(None, None)?;
    let red = composed_locally(None, everywhere)?.pixel(WIDTH_PX / 2, HEIGHT_PX / 2);
    let leaked: Vec<(u32, u32, WorkingPixel)> = (0..HEIGHT_PX)
        .flat_map(|y| (0..WIDTH_PX).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let expected = if inside_graft_box(x, y) {
                red
            } else {
                empty.pixel(x, y)
            };
            spilling.pixel(x, y) != expected
        })
        .map(|(x, y)| (x, y, spilling.pixel(x, y)))
        .collect();
    assert_eq!(leaked, []);
    Ok(())
}
