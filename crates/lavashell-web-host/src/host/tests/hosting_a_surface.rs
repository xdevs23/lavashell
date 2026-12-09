// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_window_is_attached_titled_timed_entered_and_configured() -> TestResult {
    let mut hosting = Hosting::laid_out()?;
    let surface = hosting.surface;
    assert_eq!(
        hosting.request(create(surface, window_role(WindowPlacement::Windowed)))?,
        [
            Seen::Browser(BrowserCommand::AttachSurface {
                surface,
                spec: spec(window_role(WindowPlacement::Windowed)),
            }),
            Seen::Browser(BrowserCommand::SetDocumentTitle("Notes".to_owned())),
            Seen::TimedBy(surface, FrameTimer::Display),
            Seen::Output(OutputEvent::Entered(OUTPUT, surface)),
            Seen::Surface(surface, SurfaceEvent::DensityChanged(density(2.0)?)),
            Seen::Surface(surface, SurfaceEvent::ScaleChanged(PixelScale::SQUARE)),
            configured(surface, 400.0, 300.0, Some(tiled_window())),
        ]
    );
    Ok(())
}

#[test]
fn a_surface_created_before_the_layout_enters_the_output_once_it_is_added() -> TestResult {
    let mut host = WebHost::new(OUTPUT, ShortcutModifier::Control);
    let surface = issued_surface_id(0)?;
    let lock = Role::Lock { output: OUTPUT };
    assert_eq!(
        seen(host.request(create(surface, lock.clone()))?),
        [
            Seen::Browser(BrowserCommand::AttachSurface {
                surface,
                spec: spec(lock),
            }),
            Seen::TimedBy(surface, FrameTimer::Display),
        ]
    );
    assert_eq!(
        seen(host.change_layout(layout(200.0, 100.0, 1.0))?),
        [
            Seen::Output(OutputEvent::Added(OUTPUT)),
            monitor(200.0, 100.0),
            Seen::Browser(BrowserCommand::ResizeCanvas(PixelSize::new(200, 100))),
            Seen::Output(OutputEvent::Entered(OUTPUT, surface)),
            Seen::Surface(surface, SurfaceEvent::DensityChanged(density(1.0)?)),
            Seen::Surface(surface, SurfaceEvent::ScaleChanged(PixelScale::SQUARE)),
            configured(surface, 200.0, 100.0, None),
        ]
    );
    Ok(())
}

#[test]
fn a_surface_destroyed_before_the_layout_never_enters_or_leaves_the_output() -> TestResult {
    let mut host = WebHost::new(OUTPUT, ShortcutModifier::Control);
    let surface = issued_surface_id(0)?;
    assert_eq!(
        seen(host.request(create(surface, Role::Lock { output: OUTPUT }))?).len(),
        2
    );
    assert_eq!(
        seen(host.request(PlatformRequest::Surface(SurfaceRequest::Destroy(surface)))?),
        [Seen::Browser(BrowserCommand::DetachSurface(surface))]
    );
    assert_eq!(
        seen(host.change_layout(layout(200.0, 100.0, 1.0))?)
            .into_iter()
            .filter(|seen| matches!(seen, Seen::Output(OutputEvent::Entered(..))))
            .count(),
        0
    );
    Ok(())
}

#[test]
fn a_second_surface_or_another_output_is_refused() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let shown = hosting.surface;
    let second = issued_surface_id(1)?;
    assert_eq!(
        hosting.request(create(second, window_role(WindowPlacement::Windowed)))?,
        [Seen::Refused(
            second,
            CreateRefusal::OutputOccupied {
                output: OUTPUT,
                shown
            }
        )]
    );
    let elsewhere = OutputId(9);
    let fullscreen = WindowPlacement::Fullscreen {
        output: Some(elsewhere),
    };
    assert_eq!(
        hosting.request(create(second, window_role(fullscreen)))?,
        [Seen::Refused(
            second,
            CreateRefusal::UnknownOutput(elsewhere)
        )]
    );
    Ok(())
}

#[test]
fn destroying_the_surface_releases_every_input_and_detaches_it() -> TestResult {
    let mut hosting = Hosting::focused()?;
    let surface = hosting.surface;
    assert_eq!(hosting.mouse(PointerPhase::Enter, 0)?.len(), 1);
    assert_eq!(hosting.open_text_session()?.len(), 3);
    assert_eq!(seen(hosting.host.change_accessibility(true)).len(), 1);
    let tree = TreeUpdate {
        nodes: vec![(NodeId(0), Node::new(accesskit::Role::Window))],
        tree: Some(TreeInfo::new(NodeId(0))),
        tree_id: TreeId::ROOT,
        focus: NodeId(0),
    };
    let published = hosting.request(PlatformRequest::Accessibility(
        AccessibilityRequest::Publish {
            surface,
            tree: Box::new(tree),
        },
    ))?;
    assert_eq!(published.len(), 2);
    assert_eq!(
        hosting.request(PlatformRequest::Surface(SurfaceRequest::Destroy(surface)))?,
        [
            Seen::Device(DeviceEvent::KeyboardFocus {
                keyboard: KEYBOARD,
                surface: None
            }),
            Seen::Device(DeviceEvent::PointerLeave { pointer: MOUSE }),
            Seen::Browser(BrowserCommand::Textarea(TextareaCommand::Blur)),
            Seen::Browser(BrowserCommand::Aria(AriaMutation::RemoveElement(NodeId(0)))),
            Seen::Output(OutputEvent::Left(OUTPUT, surface)),
            Seen::Browser(BrowserCommand::DetachSurface(surface)),
        ]
    );
    assert_eq!(hosting.mouse(PointerPhase::Move, 0)?, []);
    assert_eq!(hosting.key("KeyA", "a", KeyPhase::Pressed)?.0, []);
    Ok(())
}

#[test]
fn a_closing_surface_holds_the_output_until_released() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let surface = hosting.surface;
    let next = issued_surface_id(1)?;
    assert_eq!(
        hosting
            .request(PlatformRequest::Surface(SurfaceRequest::Destroy(surface)))?
            .len(),
        2
    );
    assert_eq!(
        hosting.request(PlatformRequest::Surface(SurfaceRequest::Destroy(surface)))?,
        []
    );
    assert_eq!(
        hosting.request(create(next, window_role(WindowPlacement::Windowed)))?,
        [Seen::Refused(
            next,
            CreateRefusal::OutputOccupied {
                output: OUTPUT,
                shown: surface
            }
        )]
    );
    assert_eq!(
        hosting.request(PlatformRequest::Surface(SurfaceRequest::Release(next)))?,
        []
    );
    assert_eq!(
        hosting.request(PlatformRequest::Surface(SurfaceRequest::Release(surface)))?,
        []
    );
    assert_eq!(
        hosting
            .request(create(next, window_role(WindowPlacement::Windowed)))?
            .len(),
        7
    );
    Ok(())
}

#[test]
fn detaching_the_window_detaches_the_shown_surface_only() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let surface = hosting.surface;
    assert_eq!(
        hosting.request(PlatformRequest::Surface(SurfaceRequest::DetachWindow(
            surface
        )))?,
        [Seen::Browser(BrowserCommand::DetachSurface(surface))]
    );
    let other = issued_surface_id(1)?;
    assert_eq!(
        hosting.request(PlatformRequest::Surface(SurfaceRequest::DetachWindow(
            other
        )))?,
        []
    );
    Ok(())
}

#[test]
fn the_cursor_of_the_mouse_is_shown_once_per_change() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let set = |pointer, cursor| PlatformRequest::Input(InputRequest::SetCursor(pointer, cursor));
    assert_eq!(
        hosting.request(set(MOUSE, Cursor::Text))?,
        [Seen::Browser(BrowserCommand::SetCursor("text"))]
    );
    assert_eq!(hosting.request(set(MOUSE, Cursor::Text))?, []);
    assert_eq!(hosting.request(set(PointerDevice(8), Cursor::Pointer))?, []);
    assert_eq!(
        hosting.request(set(MOUSE, Cursor::Default))?,
        [Seen::Browser(BrowserCommand::SetCursor("default"))]
    );
    Ok(())
}

#[test]
fn a_request_the_browser_cannot_serve_is_refused_as_unsupported() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let surface = hosting.surface;
    let refused = hosting
        .host
        .request(PlatformRequest::FocusGrab(FocusGrabRequest::Acquire(
            surface,
        )));
    assert!(
        matches!(
            refused,
            Err(WebHostError::Unsupported(request))
                if matches!(*request, PlatformRequest::FocusGrab(FocusGrabRequest::Acquire(grabbed)) if grabbed == surface)
        ),
        "the focus grab was not refused as unsupported"
    );
    Ok(())
}
