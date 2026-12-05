// SPDX-License-Identifier: GPL-3.0-only
use super::Screen;
use crate::test_error::TestError;
use crate::test_scenes::commands;
use lavashell_core::prelude::*;
use lavashell_core::view::frame_into_at;
use lavashell_materials::HoverOutlineShine;
use lavashell_test_fixtures::{NoText, WithoutFailures};
use std::time::Duration;

const WIDTH: u32 = 120;
const HEIGHT: u32 = 60;

fn shine() -> Result<HoverOutlineShine, TestError> {
    Ok(HoverOutlineShine::new(Color::WHITE, 30.dp(), 3.dp())?)
}

struct ShinyCard {
    view: View,
    builder: SceneBuilder,
    presses: State<u32>,
    card_shown: State<bool>,
    now: Duration,
}

impl ShinyCard {
    fn shown(shine: HoverOutlineShine) -> Result<Self, TestError> {
        let (presses, card_shown) = (State::new(0), State::new(true));
        let (counted, shown) = (presses.clone(), card_shown.clone());
        let view = View::new(lavashell_test_fixtures::facts(), move |ui| {
            let card = Modifier::new()
                .fill_max_width()
                .fill_max_height()
                .shown_when(shown.get())
                .hover_effect(shine, Corners::all(8.dp()));
            ui.layout(Axis::Vertical, card, |ui| {
                let counted = counted.clone();
                let child =
                    Modifier::new().on_activate(move |_| counted.update(|count| *count += 1));
                ui.spacer(40.dp(), 30.dp(), child);
            });
        });
        let mut card = Self {
            view,
            builder: SceneBuilder::default(),
            presses,
            card_shown,
            now: Duration::ZERO,
        };
        card.frame()?;
        Ok(card)
    }

    fn frame(&mut self) -> Result<(), TestError> {
        let size = Size::new(Dp::new(f64::from(WIDTH)), Dp::new(f64::from(HEIGHT)));
        let viewport = Viewport::new(size, Density::ONE);
        let timing = FrameTime {
            now: self.now,
            presentation: self.now,
            ..FrameTime::default()
        };
        frame_into_at(
            &mut self.view,
            viewport,
            &mut NoText,
            timing,
            &mut self.builder,
        )
        .without_failures()?;
        Ok(())
    }

    fn frame_at(&mut self, ms: u64) -> Result<(), TestError> {
        self.now = Duration::from_millis(ms);
        self.frame()
    }

    fn screen(&self) -> Result<Screen, TestError> {
        Screen::new(WIDTH, HEIGHT, Affine::IDENTITY)?.showing(commands(&self.builder.snapshot()))
    }

    fn after(&mut self, input: InputEvent) -> Result<Screen, TestError> {
        self.view.input(input);
        self.frame()?;
        self.screen()
    }
}

fn at(x: f64, y: f64) -> Point {
    Point::new(x.dp(), y.dp())
}

fn alpha(screen: &Screen, x: u32, y: u32) -> f64 {
    screen.pixel(x, y).alpha()
}

#[test]
fn the_shine_lights_the_outline_at_the_pointer_follows_it_over_a_child_and_leaves_with_it()
-> Result<(), TestError> {
    let mut card = ShinyCard::shown(shine()?)?;
    let over_child = card.after(InputEvent::Move(at(20.5, 10.0)))?;
    assert!(alpha(&over_child, 20, 1) > 0.6);
    assert_eq!(alpha(&over_child, 100, 1), 0.0);
    assert_eq!(alpha(&over_child, 100, 58), 0.0);
    assert_eq!(alpha(&over_child, 20, 10), 0.0);
    card.view.input(InputEvent::Press(at(20.5, 10.0)));
    let moved = card.after(InputEvent::Release(at(20.5, 10.0)))?;
    assert_eq!(card.presses.get(), 1);
    assert!(alpha(&moved, 20, 1) > 0.6);
    let moved = card.after(InputEvent::Move(at(100.5, 50.0)))?;
    assert!(alpha(&moved, 100, 58) > 0.6);
    assert_eq!(alpha(&moved, 20, 1), 0.0);
    assert!(alpha(&moved, 100, 58) > alpha(&moved, 80, 58));
    assert!(alpha(&moved, 80, 58) > alpha(&moved, 60, 58));
    let left = card.after(InputEvent::Leave)?;
    assert!(left.pixels().iter().all(|pixel| pixel.alpha() == 0.0));
    Ok(())
}

#[test]
fn a_card_hidden_while_its_shine_shows_brings_back_no_shine_where_the_pointer_was()
-> Result<(), TestError> {
    let fade = Tween::new(Duration::from_millis(100))
        .easing(Easing::Linear)
        .preserve_velocity(false);
    let mut card = ShinyCard::shown(shine()?.presence_motion(fade))?;
    card.view.input(InputEvent::Move(at(20.5, 10.0)));
    card.frame_at(0)?;
    card.frame_at(200)?;
    assert!(alpha(&card.screen()?, 20, 1) > 0.6);
    card.card_shown.set(false);
    card.frame_at(300)?;
    assert!((card.screen()?.pixels().iter()).all(|pixel| pixel.alpha() == 0.0));
    card.frame_at(1000)?;
    card.view.input(InputEvent::Move(at(100.5, 50.0)));
    card.card_shown.set(true);
    for ms in [1000, 1050, 1200] {
        card.frame_at(ms)?;
        let shown_again = card.screen()?;
        assert_eq!(alpha(&shown_again, 20, 1), 0.0, "{ms}");
        assert_eq!(alpha(&shown_again, 1, 10), 0.0, "{ms}");
    }
    Ok(())
}

fn shone_on(shape: Shape, pointer: Point, presence: f64) -> Result<Screen, TestError> {
    let shine = shine()?.placement(BorderPlacement::Center);
    let hover = HoverEffectInput {
        pointer,
        presence: Fraction::try_new(presence)?,
    };
    Screen::new(WIDTH, HEIGHT, Affine::IDENTITY)?
        .drawn(move |drawing| shine.paint(drawing, &shape, hover))
}

fn triangle() -> Result<Shape, TestError> {
    Ok(Shape::Contour(Polygon::new([
        Point::new(10.dp(), 50.dp()),
        Point::new(110.dp(), 50.dp()),
        Point::new(60.dp(), 10.dp()),
    ])?))
}

#[test]
fn the_shine_follows_a_polygon_outline_near_the_pointer_only() -> Result<(), TestError> {
    let screen = shone_on(triangle()?, at(20.5, 50.5), 1.0)?;
    assert!(alpha(&screen, 20, 50) > 0.6);
    assert!(alpha(&screen, 20, 50) > alpha(&screen, 40, 50));
    assert_eq!(alpha(&screen, 100, 50), 0.0);
    assert_eq!(alpha(&screen, 60, 11), 0.0);
    assert_eq!(alpha(&screen, 30, 40), 0.0);
    Ok(())
}

#[test]
fn a_half_present_shine_is_half_as_bright() -> Result<(), TestError> {
    let full = shone_on(triangle()?, at(20.5, 50.5), 1.0)?;
    let half = shone_on(triangle()?, at(20.5, 50.5), 0.5)?;
    for x in [20, 30, 40] {
        let ratio = alpha(&half, x, 50) / alpha(&full, x, 50);
        assert!((ratio - 0.5).abs() < 0.01, "{x}: {ratio}");
    }
    Ok(())
}
