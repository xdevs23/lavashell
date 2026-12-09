// SPDX-License-Identifier: GPL-3.0-only
use crate::TestError;
use crate::TestResult;
use crate::guest_side::socket_from_stdin;
use crate::host_side::{
    APP_ID, DetachCause, GraftRouting, SIXTY_HERTZ, finish_guest, host_app, new_script, play,
    spawn_guest,
};
use crate::shown::{GRAFT_SIZE, GraftShows, HOST_SIZE, PADDING, shows};
use lavashell_core::animation::{Easing, Tween};
use lavashell_core::prelude::{Axis, Color, Modifier, State, Ui, constant};
use lavashell_core::view::View;
use lavashell_draw::WorkingImage;
use lavashell_hosting::{
    FixedRate, HostedProcess, HostedProcessReport, RefreshConfig, serve_hosted_view_paced,
};
use lavashell_hosting_protocol as protocol;
use lavashell_hosting_protocol::{
    AttachedInput, AttachedOutput, FrameDue, FrameReader, FrameWriter, GuestHello, GuestList,
    GuestMessage, GuestToHost, HelloReader, HostMessage, HostToGuest, ListFlow, ListPull,
    RefreshSetting, RefreshTarget, SceneElement, SceneHead, SceneRevision, SendProgress,
    SocketReader, SocketWriter, SurfaceId, UpdateBase,
};
use lavashell_runtime::App;
use lavashell_runtime::window::Window;
use lavashell_test_fixtures::NoText;
use lavashell_test_fixtures::child_test::running_as_child;
use lavashell_test_platform::app_wakes;
use std::cell::Cell;
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::time::Duration;

const NEUTRAL: Color = Color::rgb(0x0040_4040);
const RED: Color = Color::rgb(0x00D0_2020);
const GREEN: Color = Color::rgb(0x0020_C840);
const FIFTY_MS: protocol::NonZeroDuration = constant!(match protocol::NonZeroDuration::new(
    Duration::from_millis(50)
) {
    Some(duration) => Ok(duration),
    None => Err(()),
});

fn is_green(pixels: &WorkingImage, x: u32, y: u32) -> bool {
    let [red, green, blue] = pixels.pixel(x, y).color_channels();
    green > red + 0.3 && green > blue + 0.3
}

fn connect_host(socket: UnixStream) -> Result<(App, lavashell_test_platform::AppWakes), TestError> {
    let (waking, wakes) = app_wakes();
    let mut app = App::new().facts(lavashell_test_fixtures::facts());
    let process =
        HostedProcess::connect(&app.hosted_views(), socket, move |report| match report {
            HostedProcessReport::SceneArrived(_)
            | HostedProcessReport::AccessibilityArrived(_)
            | HostedProcessReport::SurfaceUpdated(_) => {
                waking.wake();
            }
            HostedProcessReport::Detached(_) => waking.end(),
        })?;
    let window = Window::new("pacing", APP_ID).size(HOST_SIZE.width, HOST_SIZE.height);
    app.window(window, move |ui| {
        ui.layout(
            Axis::Vertical,
            Modifier::new()
                .size(HOST_SIZE.width, HOST_SIZE.height)
                .background(NEUTRAL)
                .padding(PADDING),
            |ui| process.graft(ui, GRAFT_SIZE, Modifier::new()),
        );
    })?;
    Ok((app, wakes))
}

fn connect_raw_guest() -> Result<(SocketReader<HostToGuest>, SocketWriter<GuestToHost>), TestError>
{
    let socket = socket_from_stdin()?;
    let mut output = AttachedOutput::new(socket.try_clone()?);
    GuestHello::CURRENT.write_to(&mut FrameWriter::new(&mut output))?;
    assert_eq!(output.send()?, SendProgress::AllSent);
    let input = AttachedInput::<HostToGuest>::new(socket.try_clone()?);
    let mut hello = HelloReader::new(FrameReader::new(input));
    let agreed = hello.read_host_answer(GuestHello::CURRENT)?;
    Ok((
        SocketReader::new(hello.into_frames(), agreed),
        SocketWriter::new(FrameWriter::new(output), agreed),
    ))
}

#[test]
fn fixed_display_refresh_nudges_a_guest_animation_until_it_switches_back_to_variable() -> TestResult
{
    if running_as_child() {
        let refresh = State::new(RefreshConfig::Fixed(FixedRate::Display));
        let finished = Rc::new(Cell::new(false));
        let frames = Rc::new(Cell::new(0_u32));
        let updating_refresh = refresh.clone();
        let tracking = Rc::clone(&finished);
        let counting = Rc::clone(&frames);
        let tween = Tween::new(Duration::from_millis(50)).easing(Easing::Linear);
        let started = State::new(false);
        let mut view = View::new(lavashell_test_fixtures::facts(), move |ui: &mut Ui| {
            counting.set(counting.get() + 1);
            let target = if started.get() { 1.0_f64 } else { 0.0_f64 };
            let progress = ui.animate("progress", target, tween);
            if !started.get() {
                started.set(true);
            }
            let done = progress.is_ok_and(|animation| animation.get() >= 0.99);
            if done && !tracking.replace(true) {
                updating_refresh.set(RefreshConfig::Variable);
            }
            let color = if done { GREEN } else { RED };
            ui.spacer(
                GRAFT_SIZE.width,
                GRAFT_SIZE.height,
                Modifier::new().background(color),
            );
        });
        view.invalidate();
        let socket = socket_from_stdin()?;
        serve_hosted_view_paced(socket, view, NoText, refresh)?;
        assert!(frames.get() >= 3);
        return Ok(());
    }
    let (guest, socket) = spawn_guest()?;
    let (app, wakes) = connect_host(socket)?;
    let script = new_script().record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, |pixels| {
        is_green(pixels, 70, 70)
    });
    let frames = play(app, script)?;
    finish_guest(guest)?;
    let last = frames.of_window(APP_ID).last().ok_or(TestError::NoFrame)?;
    assert!(is_green(&last.decode()?, 70, 70));
    Ok(())
}

fn send_empty_scene(
    writer: &mut SocketWriter<GuestToHost>,
    flow: &mut ListFlow<SceneHead, std::vec::IntoIter<SceneElement>>,
    revision: u64,
    base: UpdateBase<SceneRevision>,
) -> TestResult {
    flow.replace(
        SceneHead {
            revision: SceneRevision(revision),
            base,
        },
        Vec::<SceneElement>::new().into_iter(),
    )?;
    assert_eq!(writer.write_list(flow)?, SendProgress::AllSent);
    Ok(())
}

fn send_scene_refresh(
    writer: &mut SocketWriter<GuestToHost>,
    refresh: protocol::RefreshConfig,
) -> TestResult {
    assert_eq!(
        writer.write_message(
            GuestMessage::SetRefresh(RefreshSetting {
                target: RefreshTarget::Scene,
                refresh,
            }),
            &[],
        )?,
        SendProgress::AllSent
    );
    Ok(())
}

fn run_fixed_interval_guest() -> TestResult {
    let (mut reader, mut writer) = connect_raw_guest()?;
    let mut flow = ListFlow::scene();
    let mut announced = false;
    let mut dues: Vec<FrameDue> = Vec::new();
    let mut presented_count: usize = 0;
    let mut switched_to_variable = false;
    let mut variable_presented = false;
    while let Some(attached) = reader.read()? {
        match attached.read {
            HostMessage::Pull(ListPull {
                list: GuestList::Scene,
                count,
            }) => {
                flow.pull(count);
                if !announced {
                    announced = true;
                    send_scene_refresh(
                        &mut writer,
                        protocol::RefreshConfig::Fixed(protocol::FixedRate::Interval(FIFTY_MS)),
                    )?;
                    send_empty_scene(&mut writer, &mut flow, 0, UpdateBase::Empty)?;
                }
            }
            HostMessage::FrameDue(due) => {
                if switched_to_variable {
                    return Err(TestError::UnexpectedFrameDue);
                }
                assert_eq!(due.target, RefreshTarget::Scene);
                assert_eq!(due.refresh, Some(FIFTY_MS));
                dues.push(due);
                if dues.len() == 3 {
                    switched_to_variable = true;
                    send_scene_refresh(&mut writer, protocol::RefreshConfig::Variable)?;
                    send_empty_scene(
                        &mut writer,
                        &mut flow,
                        1,
                        UpdateBase::Previous(SceneRevision(0)),
                    )?;
                }
            }
            HostMessage::Presented(presented) => {
                assert_eq!(presented.target, RefreshTarget::Scene);
                assert_eq!(presented.sequence, None);
                presented_count += 1;
                if switched_to_variable {
                    variable_presented = true;
                    break;
                }
            }
            HostMessage::Viewport(_)
            | HostMessage::Facts(_)
            | HostMessage::Input(_)
            | HostMessage::Text(_)
            | HostMessage::Pull(ListPull {
                list: GuestList::Accessibility,
                ..
            })
            | HostMessage::Surface(_)
            | HostMessage::Released(_)
            | HostMessage::SurfaceLost(_)
            | HostMessage::Accessibility(_) => {}
        }
    }
    assert_eq!(dues.len(), 3);
    assert!(
        dues[1]
            .presentation
            .0
            .saturating_sub(dues[0].presentation.0)
            >= FIFTY_MS.get()
    );
    assert!(
        dues[2]
            .presentation
            .0
            .saturating_sub(dues[1].presentation.0)
            >= FIFTY_MS.get()
    );
    assert!(dues[0].sequence < dues[1].sequence);
    assert!(dues[1].sequence < dues[2].sequence);
    assert!(presented_count >= 1);
    assert!(variable_presented);
    Ok(())
}

#[test]
fn fixed_interval_refresh_nudges_on_the_requested_interval_and_stops_when_variable() -> TestResult {
    if running_as_child() {
        return run_fixed_interval_guest();
    }
    let (guest, socket) = spawn_guest()?;
    let (app, wakes) = connect_host(socket)?;
    let script = new_script().record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, |pixels| {
        shows(pixels, |shown| shown.graft == GraftShows::BrokenBox)
    });
    drop(play(app, script)?);
    finish_guest(guest)
}

#[test]
fn variable_refresh_reports_presentation_without_sending_frame_due_nudges() -> TestResult {
    if running_as_child() {
        let (mut reader, mut writer) = connect_raw_guest()?;
        let mut flow = ListFlow::scene();
        let mut sent_scene = false;
        let mut saw_presented = false;
        while let Some(attached) = reader.read()? {
            match attached.read {
                HostMessage::Pull(ListPull {
                    list: GuestList::Scene,
                    count,
                }) => {
                    flow.pull(count);
                    if !sent_scene {
                        sent_scene = true;
                        flow.replace(
                            SceneHead {
                                revision: SceneRevision(0),
                                base: UpdateBase::Empty,
                            },
                            Vec::<SceneElement>::new().into_iter(),
                        )?;
                        assert_eq!(writer.write_list(&mut flow)?, SendProgress::AllSent);
                    }
                }
                HostMessage::FrameDue(_) => {
                    return Err(TestError::UnexpectedFrameDue);
                }
                HostMessage::Presented(presented) => {
                    assert_eq!(presented.target, RefreshTarget::Scene);
                    assert_eq!(presented.sequence, None);
                    saw_presented = true;
                    break;
                }
                HostMessage::Viewport(_)
                | HostMessage::Facts(_)
                | HostMessage::Input(_)
                | HostMessage::Text(_)
                | HostMessage::Pull(ListPull {
                    list: GuestList::Accessibility,
                    ..
                })
                | HostMessage::Surface(_)
                | HostMessage::Released(_)
                | HostMessage::SurfaceLost(_)
                | HostMessage::Accessibility(_) => {}
            }
        }
        assert!(saw_presented);
        return Ok(());
    }
    let (guest, socket) = spawn_guest()?;
    let (app, wakes) = connect_host(socket)?;
    let script = new_script().record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, |pixels| {
        shows(pixels, |shown| shown.graft == GraftShows::BrokenBox)
    });
    drop(play(app, script)?);
    finish_guest(guest)
}

#[test]
fn setting_refresh_on_an_unknown_surface_detaches_the_guest() -> TestResult {
    if running_as_child() {
        let (mut reader, mut writer) = connect_raw_guest()?;
        assert_eq!(
            writer.write_message(
                GuestMessage::SetRefresh(RefreshSetting {
                    target: RefreshTarget::Surface(SurfaceId(42)),
                    refresh: protocol::RefreshConfig::Fixed(protocol::FixedRate::Display),
                }),
                &[],
            )?,
            SendProgress::AllSent
        );
        while reader.read()?.is_some() {}
        return Ok(());
    }
    let (guest, socket) = spawn_guest()?;
    let (host, detaches) = host_app(socket, GraftRouting::Passes)?;
    let script = new_script().record_until_shown(APP_ID, &host.wakes, SIXTY_HERTZ, |pixels| {
        shows(pixels, |shown| shown.graft == GraftShows::BrokenBox)
    });
    drop(play(host.app, script)?);
    finish_guest(guest)?;
    assert_eq!(detaches.causes(), [DetachCause::UnknownSurface]);
    Ok(())
}
