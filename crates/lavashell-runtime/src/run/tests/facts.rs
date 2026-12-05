// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::platform_facts;
use lavashell_actor::Closed;
use lavashell_core::geometry::Color;
use lavashell_core::prelude::Modifier;
use lavashell_core::scene::TEXT_STYLE;
use lavashell_core::units::SpExt;

#[test]
fn facts_sent_from_another_thread_reach_the_window_during_the_run_and_fail_once_it_ended()
-> TestResult {
    let surface = issued_surface_id(0)?;
    let sent = PlatformFacts {
        text_size: 20.sp(),
        foreground: Color::rgb(0x00ab_cdef),
        ..lavashell_test_fixtures::facts()
    };
    let inks = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&inks);
    let mut app = App::new().facts(lavashell_test_fixtures::facts());
    let window = Window::new("window", "test.app").size(100.dp(), 100.dp());
    app.window(window, move |ui| {
        let style = ui.local(&TEXT_STYLE);
        record.borrow_mut().push((style.color, style.size));
        ui.text("text", Modifier::new());
    })?;
    let expected = (sent.foreground, sent.text_size);
    let composed = Rc::clone(&inks);
    let app = app.exit_when(move || composed.borrow().last() == Some(&expected));
    let sender = app.facts_sender();
    let (from_the_platform, replacement) = (sender.clone(), sent.clone());
    let run = run_scripted(host([]), Capability::ALL, app.into_setup(), move |wire| {
        wire.attach(surface)?;
        from_the_platform.send(replacement)?;
        wire.event(configured(surface, Size::new(100.dp(), 100.dp())))?;
        wire.finish()
    });
    run.outcome?;
    assert_eq!(inks.borrow().last(), Some(&expected));
    assert_eq!(
        sender.send(sent),
        Err(platform_facts::Error::SendFacts(Closed))
    );
    Ok(())
}
