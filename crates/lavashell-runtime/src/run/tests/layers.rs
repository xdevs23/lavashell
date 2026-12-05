// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_host::popover;
use crate::view_messages::MessageSender;
use lavashell_core::reactive::State;
use lavashell_core::ui::Ui;
use lavashell_platform::Role;

const CYCLES: usize = 3;

struct DroppedWithTheView(Rc<Cell<u32>>);

impl Drop for DroppedWithTheView {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

fn shown_by_messages(shown: &State<bool>, setup: &mut RuntimeSetup) -> MessageSender<bool> {
    let showing = shown.clone();
    (setup.messages).add(move |show: bool| showing.set(show))
}

fn created_panels(requests: &[PlatformRequest]) -> Vec<SurfaceId> {
    (surface_requests(requests).into_iter())
        .filter_map(|request| match request {
            SurfaceRequest::Create { surface, spec } if matches!(spec.role, Role::Panel(_)) => {
                Some(surface)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_hidden_layer_is_destroyed_detached_and_released_and_its_view_is_dropped() -> TestResult {
    let panel = issued_surface_id(0)?;
    let shown = State::new(true);
    let dropped = Rc::new(Cell::new(0_u32));
    let counted = Rc::clone(&dropped);
    let compose = move |ui: &mut Ui| {
        let _kept_by_the_view = ui.state("alive", || DroppedWithTheView(Rc::clone(&counted)));
    };
    let mut setup = runtime_setup(vec![popover(&shown, compose)]);
    let dropped_at_each_message = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&dropped_at_each_message);
    let showing = shown.clone();
    let sender = (setup.messages).add(move |show: bool| {
        recorded.borrow_mut().push(dropped.get());
        showing.set(show);
    });
    end_on_marker(&mut setup);
    let run = run_scripted(host([]), Capability::ALL, setup, move |mut wire| {
        wire.attach(panel)?;
        sender.send(false)?;
        wire.await_surface_request(&SurfaceRequest::Destroy(panel))?;
        wire.detach(panel)?;
        wire.await_surface_request(&SurfaceRequest::Release(panel))?;
        sender.send(false)?;
        wire.end_marker()?;
        wire.finish()
    });
    let requests = run.requests()?;
    assert!(matches!(
        surface_requests(&requests).as_slice(),
        [
            SurfaceRequest::Create { surface: created, .. },
            SurfaceRequest::Destroy(destroyed),
            SurfaceRequest::Release(released)
        ] if *created == panel && *destroyed == panel && *released == panel
    ));
    assert_eq!(*dropped_at_each_message.borrow(), [0, 1]);
    Ok(())
}

#[test]
fn a_layer_shown_and_hidden_again_and_again_leaves_no_surface_in_the_renderer() -> TestResult {
    let shown = State::new(true);
    let mut setup = runtime_setup(vec![popover(&shown, |_| {})]);
    let sender = shown_by_messages(&shown, &mut setup);
    end_on_marker(&mut setup);
    let surfaces = (0..).map(issued_surface_id).take(CYCLES + 1);
    let surfaces = surfaces.collect::<Result<Vec<_>, _>>()?;
    let (cycled, last) = (surfaces[..CYCLES].to_vec(), surfaces[CYCLES]);
    let (entries, entries_after_retire) = mpsc::channel();
    let backend = TestBackend::counting_surface_entries(entries);
    let run = run_scripted_on(
        Some(backend),
        host([]),
        Capability::ALL,
        setup,
        move |mut wire| {
            for surface in cycled {
                wire.await_create(surface)?;
                wire.attach(surface)?;
                sender.send(false)?;
                wire.await_surface_request(&SurfaceRequest::Destroy(surface))?;
                wire.detach(surface)?;
                wire.await_surface_request(&SurfaceRequest::Release(surface))?;
                sender.send(true)?;
            }
            wire.await_create(last)?;
            wire.end_marker()?;
            wire.finish()
        },
    );
    let requests = run.requests()?;
    assert_eq!(created_panels(&requests), surfaces);
    let entries: Vec<usize> = entries_after_retire.try_iter().collect();
    assert_eq!(entries, vec![0; CYCLES]);
    Ok(())
}

#[test]
fn a_message_from_another_thread_shows_a_hidden_layer() -> TestResult {
    let panel = issued_surface_id(0)?;
    let shown = State::new(false);
    let mut setup = runtime_setup(vec![popover(&shown, |_| {})]);
    let sender = shown_by_messages(&shown, &mut setup);
    end_on_marker(&mut setup);
    let run = run_scripted(host([]), Capability::ALL, setup, move |mut wire| {
        sender.send(true)?;
        wire.await_create(panel)?;
        wire.end_marker()?;
        wire.finish()
    });
    let requests = run.requests()?;
    assert_eq!(created_panels(&requests), [panel]);
    Ok(())
}
