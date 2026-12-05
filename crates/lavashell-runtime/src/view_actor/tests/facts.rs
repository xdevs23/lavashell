// SPDX-License-Identifier: GPL-3.0-only
use super::frames::{composed, wanted_view_state};
use super::*;
use crate::scheduler::ViewState;
use crate::test_host::popover;
use lavashell_core::geometry::Color;
use lavashell_core::prelude::Modifier;
use lavashell_core::reactive::State;
use lavashell_core::scene::TEXT_STYLE;
use lavashell_core::ui::Ui;
use lavashell_core::units::{Sp, SpExt};
use lavashell_core::view::frame_into;

type Ink = (Color, Sp);

type Inks = Rc<RefCell<Vec<Ink>>>;

fn replaced() -> PlatformFacts {
    PlatformFacts {
        text_size: 20.sp(),
        foreground: Color::rgb(0x00ab_cdef),
        ..lavashell_test_fixtures::facts()
    }
}

fn ink_of(facts: &PlatformFacts) -> Ink {
    (facts.foreground, facts.text_size)
}

fn reading_ink(inks: &Inks) -> impl FnMut(&mut Ui) + 'static {
    let record = Rc::clone(inks);
    move |ui| {
        let style = ui.local(&TEXT_STYLE);
        record.borrow_mut().push((style.color, style.size));
        ui.text("text", Modifier::new());
    }
}

fn window_reading(window: Window, inks: &Inks) -> SurfaceSetup {
    let view = View::new(lavashell_test_fixtures::facts(), reading_ink(inks));
    SurfaceSetup::Window(window, Box::new(view))
}

pub(super) fn sized_window() -> Window {
    Window::new("window", "test.app").size(100.dp(), 100.dp())
}

pub(super) fn compose(views: &mut Views, surface: SurfaceId) -> TestResult {
    let view = (views.actor.surfaces.records_mut().open_view_mut(surface))
        .ok_or(TestError::Missing("the open view"))?;
    let viewport = Viewport::new(Size::new(100.dp(), 100.dp()), Density::ONE);
    (frame_into(view, viewport, &mut NoText, &mut RecordedScene::default())).without_failures()?;
    Ok(())
}

fn only_read(inks: &Inks, expected: Ink) -> bool {
    let inks = inks.borrow();
    !inks.is_empty() && inks.iter().all(|ink| *ink == expected)
}

#[test]
fn sent_facts_reach_every_open_view_and_change_the_composed_window() -> TestResult {
    let (window_inks, layer_inks) = (Inks::default(), Inks::default());
    let bar = Layer::new(LayerSurface::new("bar"), reading_ink(&layer_inks));
    let setup = runtime_setup(vec![
        window_reading(sized_window(), &window_inks),
        SurfaceSetup::Panel(bar),
    ]);
    let sender = setup.facts.sender();
    let mut views = composed(setup)?;
    assert_eq!(wanted_view_state(&views)?, ViewState::Unchanged);
    sender.send(replaced())?;
    views.actor.handle(ViewInput::Facts)?;
    assert_eq!(wanted_view_state(&views)?, ViewState::Changed);
    for surface in [window_surface()?, surface_1()?] {
        compose(&mut views, surface)?;
    }
    let expected = Some(ink_of(&replaced()));
    assert_eq!(window_inks.borrow().last().copied(), expected);
    assert_eq!(layer_inks.borrow().last().copied(), expected);
    Ok(())
}

#[test]
fn sent_facts_leave_the_overrides_and_the_locals_the_host_reported_in_effect() -> TestResult {
    let read = Rc::new(RefCell::new(Vec::new()));
    let reading = Rc::clone(&read);
    let view = View::new(lavashell_test_fixtures::facts(), move |ui| {
        let ink = ui.local(&TEXT_STYLE).color;
        let preferences = (ui.local(&CONTRAST), ui.local(&LAYOUT_DIRECTION));
        reading.borrow_mut().push((preferences, ink));
    });
    let mut setup = runtime_setup(vec![SurfaceSetup::Window(sized_window(), Box::new(view))]);
    setup.preference_overrides.contrast = Some(ContrastPreference::More);
    let sender = setup.facts.sender();
    let mut views = Views::start(setup, Capability::ALL, host([]))?;
    let reported = LocalReport::value(&LAYOUT_DIRECTION, LayoutDirection::RightToLeft);
    views.play([PlatformEvent::Local(reported)])?;
    let sent = PlatformFacts {
        layout_direction: LayoutDirection::LeftToRight,
        ..replaced()
    };
    sender.send(sent.clone())?;
    views.feed(vec![ViewInput::Facts])?;
    compose(&mut views, window_surface()?)?;
    let kept = (ContrastPreference::More, LayoutDirection::RightToLeft);
    assert_eq!(read.borrow().last(), Some(&(kept, sent.foreground)));
    Ok(())
}

#[test]
fn a_layer_shown_after_the_facts_were_sent_is_measured_and_composed_with_them() -> TestResult {
    let shown = State::new(false);
    let inks = Inks::default();
    let setup = runtime_setup(vec![popover(&shown, reading_ink(&inks))]);
    let sender = setup.facts.sender();
    let mut views = Views::start(setup, Capability::ALL, host([]))?;
    sender.send(replaced())?;
    views.feed(vec![ViewInput::Facts])?;
    shown.set(true);
    assert_eq!(created(&views.step([])?).len(), 1);
    compose(&mut views, surface_0()?)?;
    assert!(only_read(&inks, ink_of(&replaced())));
    Ok(())
}

#[test]
fn facts_sent_before_the_views_start_are_the_ones_a_window_is_measured_with() -> TestResult {
    let inks = Inks::default();
    let window = Window::new("window", "test.app");
    let setup = runtime_setup(vec![window_reading(window, &inks)]);
    setup.facts.sender().send(replaced())?;
    let _views = Views::start(setup, Capability::ALL, host([]))?;
    assert!(only_read(&inks, ink_of(&replaced())));
    Ok(())
}
