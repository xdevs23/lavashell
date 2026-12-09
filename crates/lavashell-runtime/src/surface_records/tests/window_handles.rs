// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_host::closed_hosted_views;
use lavashell_core::FlagSet;
use lavashell_core::window::ExportedWindowIdentifier;

fn offering_all() -> WindowState {
    WindowState {
        capabilities: WindowCapabilities::all(),
        ..WindowState::default()
    }
}

fn configure_offering_all() -> SurfaceEvent {
    SurfaceEvent::Configured {
        width: None,
        height: None,
        token: None,
        window: Some(offering_all()),
    }
}

struct ComposedWindow {
    records: SurfaceRecords,
    surface: SurfaceId,
    window: Rc<RefCell<Option<WindowHandle>>>,
}

impl ComposedWindow {
    fn open() -> TestResult<Self> {
        let mut records =
            SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
        let window = Rc::new(RefCell::new(None));
        let composed = Rc::clone(&window);
        let view = View::new(lavashell_test_fixtures::facts(), move |ui| {
            *composed.borrow_mut() = ui.local(&WINDOW);
        });
        let surface = records.open(view, Size::new(10.dp(), 10.dp()), Density::ONE, None)?;
        Ok(Self {
            records,
            surface,
            window,
        })
    }

    fn handle(&mut self, event: &SurfaceEvent) -> TestResult<Option<SurfaceRequest>> {
        let request = self.records.handle(self.surface, event);
        frame(&mut self.records, self.surface)?;
        Ok(request)
    }

    fn composed(&self) -> Option<(WindowState, Option<ExportedWindowIdentifier>)> {
        (self.window.borrow().as_ref())
            .map(|window| (window.state(), window.exported_identifier().cloned()))
    }

    fn request(&self, request: WindowRequest) -> Option<Result<(), WindowRequestRefusal>> {
        (self.window.borrow().as_ref()).map(|window| window.request(request))
    }
}

#[test]
fn a_window_lost_and_configured_again_in_the_same_state_takes_requests_again() -> TestResult {
    let mut window = ComposedWindow::open()?;
    assert_eq!(window.handle(&configure_offering_all())?, None);
    let detach = Some(SurfaceRequest::DetachWindow(window.surface));
    assert_eq!(window.handle(&SurfaceEvent::WindowLost)?, detach);
    assert_eq!(window.handle(&configure_offering_all())?, None);
    assert_eq!(window.request(WindowRequest::Minimize), Some(Ok(())));
    assert_eq!(
        window.records.take_window_requests(),
        [(window.surface, WindowRequest::Minimize)]
    );
    Ok(())
}

fn exported(handle: &str) -> TestResult<ExportedWindowIdentifier> {
    Ok(ExportedWindowIdentifier::wayland(handle)?)
}

fn maximized() -> WindowState {
    WindowState {
        maximized: true,
        ..offering_all()
    }
}

fn configure_maximized() -> SurfaceEvent {
    SurfaceEvent::Configured {
        width: None,
        height: None,
        token: None,
        window: Some(maximized()),
    }
}

#[test]
fn an_identifier_exported_before_the_first_configure_reaches_the_view_with_the_window() -> TestResult
{
    let mut window = ComposedWindow::open()?;
    let identifier = exported("e8f1")?;
    assert_eq!(
        window.handle(&SurfaceEvent::WindowExported(identifier.clone()))?,
        None
    );
    assert_eq!(window.composed(), None);
    assert_eq!(window.handle(&configure_offering_all())?, None);
    assert_eq!(window.composed(), Some((offering_all(), Some(identifier))));
    Ok(())
}

#[test]
fn an_identifier_exported_after_the_configure_changes_the_view_and_keeps_the_state() -> TestResult {
    let mut window = ComposedWindow::open()?;
    assert_eq!(window.handle(&configure_maximized())?, None);
    assert_eq!(window.composed(), Some((maximized(), None)));
    let identifier = exported("e8f1")?;
    let export = SurfaceEvent::WindowExported(identifier.clone());
    assert_eq!(window.records.handle(window.surface, &export), None);
    assert!(needs_frame(&window.records, window.surface));
    frame(&mut window.records, window.surface)?;
    assert_eq!(window.composed(), Some((maximized(), Some(identifier))));
    Ok(())
}

#[test]
fn later_configures_keep_the_identifier_and_a_new_export_replaces_it() -> TestResult {
    let mut window = ComposedWindow::open()?;
    let first = exported("e8f1")?;
    assert_eq!(window.handle(&configure_offering_all())?, None);
    assert_eq!(
        window.handle(&SurfaceEvent::WindowExported(first.clone()))?,
        None
    );
    assert_eq!(window.handle(&configure_maximized())?, None);
    assert_eq!(window.composed(), Some((maximized(), Some(first))));
    let second = exported("c0de")?;
    assert_eq!(
        window.handle(&SurfaceEvent::WindowExported(second.clone()))?,
        None
    );
    assert_eq!(window.composed(), Some((maximized(), Some(second))));
    Ok(())
}

#[test]
fn a_lost_window_gives_up_its_identifier_until_it_is_exported_again() -> TestResult {
    let mut window = ComposedWindow::open()?;
    assert_eq!(window.handle(&configure_offering_all())?, None);
    assert_eq!(
        window.handle(&SurfaceEvent::WindowExported(exported("e8f1")?))?,
        None
    );
    let detach = Some(SurfaceRequest::DetachWindow(window.surface));
    assert_eq!(window.handle(&SurfaceEvent::WindowLost)?, detach);
    assert_eq!(window.composed(), Some((offering_all(), None)));
    assert_eq!(window.handle(&configure_offering_all())?, None);
    assert_eq!(window.composed(), Some((offering_all(), None)));
    let again = exported("c0de")?;
    assert_eq!(
        window.handle(&SurfaceEvent::WindowExported(again.clone()))?,
        None
    );
    assert_eq!(window.composed(), Some((offering_all(), Some(again))));
    Ok(())
}

#[test]
fn a_closed_window_gives_up_its_identifier_and_a_later_export_changes_nothing() -> TestResult {
    let mut window = ComposedWindow::open()?;
    assert_eq!(window.handle(&configure_offering_all())?, None);
    assert_eq!(
        window.handle(&SurfaceEvent::WindowExported(exported("e8f1")?))?,
        None
    );
    let destroy = Some(SurfaceRequest::Destroy(window.surface));
    assert_eq!(
        window.records.handle(window.surface, &SurfaceEvent::Closed),
        destroy
    );
    assert_eq!(window.composed(), Some((offering_all(), None)));
    let late = SurfaceEvent::WindowExported(exported("c0de")?);
    assert_eq!(window.records.handle(window.surface, &late), None);
    assert_eq!(window.composed(), Some((offering_all(), None)));
    window.records.retire(window.surface);
    assert_eq!(window.records.handle(window.surface, &late), None);
    Ok(())
}
