// SPDX-License-Identifier: GPL-3.0-only
use super::*;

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
        let mut records = SurfaceRecords::new(&PreferenceOverrides::default());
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
