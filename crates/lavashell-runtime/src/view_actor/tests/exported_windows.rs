// SPDX-License-Identifier: GPL-3.0-only
use super::frames::{composed, wanted_view_state};
use super::*;
use crate::scheduler::ViewState;
use lavashell_core::view::frame_into;
use lavashell_core::window::{ExportedWindowIdentifier, WINDOW as WINDOW_LOCAL, WindowState};
use lavashell_platform::SurfaceEvent;

type Identifiers = Rc<RefCell<Vec<Option<ExportedWindowIdentifier>>>>;

fn window_reading_identifier(identifiers: &Identifiers) -> SurfaceSetup {
    let read = Rc::clone(identifiers);
    let view = View::new(lavashell_test_fixtures::facts(), move |ui| {
        let window = ui.local(&WINDOW_LOCAL);
        let identifier = window
            .as_ref()
            .and_then(|window| window.exported_identifier());
        read.borrow_mut().push(identifier.cloned());
    });
    let described = Window::new("window", "test.app").size(100.dp(), 100.dp());
    SurfaceSetup::Window(described, Box::new(view))
}

fn compose(views: &mut Views) -> TestResult {
    let surface = window_surface()?;
    let view = (views.actor.surfaces.records_mut().open_view_mut(surface))
        .ok_or(TestError::Missing("the open view"))?;
    let viewport = Viewport::new(Size::new(100.dp(), 100.dp()), Density::ONE);
    (frame_into(view, viewport, &mut NoText, &mut RecordedScene::default())).without_failures()?;
    Ok(())
}

#[test]
fn an_exported_window_marks_its_view_changed_and_the_view_reads_the_identifier() -> TestResult {
    let identifiers = Identifiers::default();
    let mut views = composed(runtime_setup(vec![window_reading_identifier(&identifiers)]))?;
    let configure = SurfaceEvent::Configured {
        width: None,
        height: None,
        token: None,
        window: Some(WindowState::default()),
    };
    views.play([PlatformEvent::Surface(window_surface()?, configure)])?;
    compose(&mut views)?;
    assert_eq!(identifiers.borrow().last(), Some(&None));
    assert_eq!(wanted_view_state(&views)?, ViewState::Unchanged);
    let identifier = ExportedWindowIdentifier::wayland("e8f1")?;
    let exported = SurfaceEvent::WindowExported(identifier.clone());
    views.play([PlatformEvent::Surface(window_surface()?, exported)])?;
    assert_eq!(wanted_view_state(&views)?, ViewState::Changed);
    compose(&mut views)?;
    assert_eq!(identifiers.borrow().last(), Some(&Some(identifier)));
    Ok(())
}
