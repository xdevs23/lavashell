// SPDX-License-Identifier: GPL-3.0-only
use crate::host_side::{
    APP_ID, IN_ACTIVATED_BOX, SIXTY_HERTZ, ScriptedInput, finish_guest, new_script, play,
    spawn_guest,
};
use crate::shown::{GRAFT_SIZE, HOST_SIZE, PADDING};
use crate::{TestError, TestResult};
use lavashell_core::geometry::{Axis, Color, Size};
use lavashell_core::input_method::TextCommand;
use lavashell_core::preferences::{CONTRAST, ContrastPreference, REDUCED_TRANSPARENCY};
use lavashell_core::reactive::State;
use lavashell_core::ui::{Modifier, TextFieldOptions, Ui};
use lavashell_core::units::Dp;
use lavashell_core::view::{Cursor, View};
use lavashell_draw::WorkingImage;
use lavashell_hosting::{HostedProcess, HostedProcessReport, serve_hosted_view};
use lavashell_hosting_protocol::{
    AttachedInput, AttachedOutput, FrameReader, FrameWriter, GuestHello, GuestMessage, GuestToHost,
    HelloReader, HostMessage, HostToGuest, Primaries, RefreshConfig, RgbFormat, SendProgress,
    SocketReader, SocketWriter, SurfaceAccess, SurfaceAlpha, SurfaceAnswer, SurfaceId,
    SurfaceOutcome, SurfacePixels, SurfaceRefusal, SurfaceRequest, SurfaceSize, Transfer,
};
use lavashell_platform::{InputRequest, SurfaceEvent};
use lavashell_runtime::App;
use lavashell_runtime::window::Window;
use lavashell_test_fixtures::child_test::running_as_child;
use lavashell_test_fixtures::{NoText, issued_surface_id};
use lavashell_test_platform::{AppWakeSender, AppWakes, app_wakes};
use std::io;
use std::num::{NonZeroU8, NonZeroU32};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;

const SECOND_APP_ID: &str = "test.hosting.second";
const GREEN: Color = Color::rgb(0x0020_C020);
const BLUE: Color = Color::rgb(0x0020_40E0);
const RED: Color = Color::rgb(0x00E0_2020);
const NEUTRAL: Color = Color::rgb(0x0080_8080);

fn socket_from_stdin() -> io::Result<UnixStream> {
    Ok(UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?))
}

fn is_green(pixels: &WorkingImage, x: u32, y: u32) -> bool {
    let [red, green, blue] = pixels.pixel(x, y).color_channels();
    green > red + 0.2 && green > blue + 0.2
}

fn is_blue(pixels: &WorkingImage, x: u32, y: u32) -> bool {
    let [red, green, blue] = pixels.pixel(x, y).color_channels();
    blue > red + 0.2 && blue > green + 0.2
}

fn is_red(pixels: &WorkingImage, x: u32, y: u32) -> bool {
    let [red, green, blue] = pixels.pixel(x, y).color_channels();
    red > green + 0.2 && red > blue + 0.2
}

fn wake_observer(wakes: AppWakeSender) -> impl FnMut(HostedProcessReport<'_>) + 'static {
    move |report| match report {
        HostedProcessReport::SceneArrived(_)
        | HostedProcessReport::AccessibilityArrived(_)
        | HostedProcessReport::SurfaceUpdated(_) => {
            wakes.wake();
        }
        HostedProcessReport::Detached(_) => wakes.end(),
    }
}

fn serve_custom_guest(compose: impl FnMut(&mut Ui) + 'static) -> TestResult {
    let view = View::new(lavashell_test_fixtures::facts(), compose);
    Ok(serve_hosted_view(socket_from_stdin()?, view, NoText)?)
}

fn connect_app(
    socket: UnixStream,
    compose_host: impl FnOnce(&mut App, HostedProcess, AppWakeSender) -> Result<(), TestError>,
) -> Result<(App, AppWakes), TestError> {
    let (waking, wakes) = app_wakes();
    let mut app = App::new().facts(lavashell_test_fixtures::facts());
    let process =
        HostedProcess::connect(&app.hosted_views(), socket, wake_observer(waking.clone()))?;
    compose_host(&mut app, process, waking)?;
    Ok((app, wakes))
}

#[test]
fn host_preferences_including_contrast_and_reduced_transparency_reach_the_guest() -> TestResult {
    if running_as_child() {
        return serve_custom_guest(|ui| {
            let color = if ui.local(&CONTRAST) == ContrastPreference::More
                && ui.local(&REDUCED_TRANSPARENCY)
            {
                GREEN
            } else {
                BLUE
            };
            ui.spacer(
                GRAFT_SIZE.width,
                GRAFT_SIZE.height,
                Modifier::new().background(color),
            );
        });
    }
    let (guest, socket) = spawn_guest()?;
    let (app, wakes) = connect_app(socket, |app, process, _| {
        let window = Window::new("prefs", APP_ID).size(HOST_SIZE.width, HOST_SIZE.height);
        app.window(window, move |ui| {
            ui.provide(&CONTRAST, ContrastPreference::More, |ui| {
                ui.provide(&REDUCED_TRANSPARENCY, true, |ui| {
                    ui.layout(
                        Axis::Vertical,
                        Modifier::new()
                            .size(HOST_SIZE.width, HOST_SIZE.height)
                            .background(NEUTRAL)
                            .padding(PADDING),
                        |ui| process.graft(ui, GRAFT_SIZE, Modifier::new()),
                    );
                });
            });
        })?;
        Ok(())
    })?;
    let script = new_script().record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, |pixels| {
        is_green(pixels, 70, 70)
    });
    let frames = play(app, script)?;
    finish_guest(guest)?;
    let last = frames.of_window(APP_ID).last().ok_or(TestError::NoFrame)?;
    assert!(is_green(&last.decode()?, 70, 70));
    Ok(())
}

#[test]
fn a_cursor_from_the_guest_reaches_the_host_platform() -> TestResult {
    if running_as_child() {
        return serve_custom_guest(|ui| {
            ui.spacer(
                GRAFT_SIZE.width,
                GRAFT_SIZE.height,
                Modifier::new().background(GREEN).cursor(Cursor::Pointer),
            );
        });
    }
    let (guest, socket) = spawn_guest()?;
    let (app, wakes) = connect_app(socket, |app, process, _| {
        let window = Window::new("cursor", APP_ID).size(HOST_SIZE.width, HOST_SIZE.height);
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
        Ok(())
    })?;
    let script = new_script()
        .record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, |pixels| {
            is_green(pixels, 70, 70)
        })
        .enter_pointer(IN_ACTIVATED_BOX)?
        .record_until_rest(SIXTY_HERTZ);
    let frames = play(app, script)?;
    finish_guest(guest)?;
    assert!(
        (frames.input_requests().iter())
            .any(|request| matches!(request, InputRequest::SetCursor(_, Cursor::Pointer)))
    );
    Ok(())
}

#[test]
fn resizing_the_graft_sends_the_new_viewport_to_the_guest() -> TestResult {
    if running_as_child() {
        return serve_custom_guest(|ui| {
            ui.spacer(
                Dp::ZERO,
                Dp::ZERO,
                Modifier::new()
                    .fill_max_width()
                    .fill_max_height()
                    .background(GREEN),
            );
        });
    }
    let (guest, socket) = spawn_guest()?;
    let wide = State::new(false);
    let (app, wakes) = connect_app(socket, |app, process, _| {
        let widening = wide.clone();
        let window = Window::new("resize", APP_ID).size(HOST_SIZE.width, HOST_SIZE.height);
        app.window(window, move |ui| {
            let width = if widening.get() {
                GRAFT_SIZE.width
            } else {
                Dp::new(100.0)
            };
            ui.layout(
                Axis::Vertical,
                Modifier::new()
                    .size(HOST_SIZE.width, HOST_SIZE.height)
                    .background(NEUTRAL)
                    .padding(PADDING),
                |ui| {
                    process.graft(ui, Size::new(width, GRAFT_SIZE.height), Modifier::new());
                },
            );
        })?;
        Ok(())
    })?;
    let mut app = app;
    let expand = app.on_message(move |()| wide.set(true));
    let script = new_script()
        .record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, |pixels| {
            is_green(pixels, 70, 70) && !is_green(pixels, 170, 70)
        })
        .perform(move || expand.send(()).map_err(io::Error::other))
        .record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, |pixels| {
            is_green(pixels, 170, 70)
        });
    let frames = play(app, script)?;
    finish_guest(guest)?;
    let last = frames.of_window(APP_ID).last().ok_or(TestError::NoFrame)?;
    assert!(is_green(&last.decode()?, 170, 70));
    Ok(())
}

#[test]
fn text_typed_in_the_host_reaches_a_focused_field_in_the_guest() -> TestResult {
    if running_as_child() {
        let typed = State::new(String::new());
        let focused = State::new(false);
        return serve_custom_guest(move |ui| {
            let value = typed.get();
            let updating = typed.clone();
            let focusing = focused.clone();
            let color = if value == "ok" {
                GREEN
            } else if focused.get() {
                RED
            } else {
                BLUE
            };
            ui.text_input(
                value,
                TextFieldOptions::default(),
                Modifier::new()
                    .size(GRAFT_SIZE.width, GRAFT_SIZE.height)
                    .background(color)
                    .on_pointer(move |_| focusing.set(true)),
                move |next| updating.set(next),
            );
        });
    }
    let (guest, socket) = spawn_guest()?;
    let (app, wakes) = connect_app(socket, |app, process, _| {
        let window = Window::new("text", APP_ID).size(HOST_SIZE.width, HOST_SIZE.height);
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
        Ok(())
    })?;
    let script = new_script()
        .record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, |pixels| {
            is_blue(pixels, 70, 70)
        })
        .click(IN_ACTIVATED_BOX, 1)?
        .record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, |pixels| is_red(pixels, 70, 70))
        .report((
            issued_surface_id(0)?,
            SurfaceEvent::Text(TextCommand::Commit("ok".to_owned())),
        ))
        .record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, |pixels| {
            is_green(pixels, 70, 70)
        });
    let frames = play(app, script)?;
    finish_guest(guest)?;
    assert!((frames.text_input_requests().iter()).any(|request| request.session.is_some()));
    let last = frames.of_window(APP_ID).last().ok_or(TestError::NoFrame)?;
    assert!(is_green(&last.decode()?, 70, 70));
    Ok(())
}

#[test]
fn a_hosted_view_rebuilds_its_scene_when_moved_to_another_window() -> TestResult {
    if running_as_child() {
        return serve_custom_guest(|ui| {
            ui.spacer(
                GRAFT_SIZE.width,
                GRAFT_SIZE.height,
                Modifier::new().background(GREEN),
            );
        });
    }
    let (guest, socket) = spawn_guest()?;
    let in_second = State::new(false);
    let (app, wakes) = connect_app(socket, |app, process, _| {
        let process = std::rc::Rc::new(process);
        let first_process = std::rc::Rc::clone(&process);
        let first_moved = in_second.clone();
        let first = Window::new("first", APP_ID).size(HOST_SIZE.width, HOST_SIZE.height);
        app.window(first, move |ui| {
            ui.layout(
                Axis::Vertical,
                Modifier::new()
                    .size(HOST_SIZE.width, HOST_SIZE.height)
                    .background(NEUTRAL)
                    .padding(PADDING),
                |ui| {
                    if !first_moved.get() {
                        first_process.graft(ui, GRAFT_SIZE, Modifier::new());
                    }
                },
            );
        })?;
        let second_moved = in_second.clone();
        let second = Window::new("second", SECOND_APP_ID).size(HOST_SIZE.width, HOST_SIZE.height);
        app.window(second, move |ui| {
            ui.layout(
                Axis::Vertical,
                Modifier::new()
                    .size(HOST_SIZE.width, HOST_SIZE.height)
                    .background(NEUTRAL)
                    .padding(PADDING),
                |ui| {
                    if second_moved.get() {
                        process.graft(ui, GRAFT_SIZE, Modifier::new());
                    }
                },
            );
        })?;
        Ok(())
    })?;
    let mut app = app;
    let move_graft = app.on_message(move |()| in_second.set(true));
    let script = new_script()
        .record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, |pixels| {
            is_green(pixels, 70, 70)
        })
        .perform(move || move_graft.send(()).map_err(io::Error::other))
        .record_until_shown(SECOND_APP_ID, &wakes, SIXTY_HERTZ, |pixels| {
            is_green(pixels, 70, 70)
        });
    let frames = play(app, script)?;
    finish_guest(guest)?;
    let second_last = frames
        .of_window(SECOND_APP_ID)
        .last()
        .ok_or(TestError::NoFrame)?;
    assert!(is_green(&second_last.decode()?, 70, 70));
    Ok(())
}

#[test]
fn the_host_refuses_surface_requests_as_unavailable_without_dma_buf_support() -> TestResult {
    if running_as_child() {
        let socket = socket_from_stdin()?;
        let mut output = AttachedOutput::new(socket.try_clone()?);
        GuestHello::CURRENT.write_to(&mut FrameWriter::new(&mut output))?;
        assert_eq!(output.send()?, SendProgress::AllSent);
        let input = AttachedInput::<HostToGuest>::new(socket.try_clone()?);
        let mut hello = HelloReader::new(FrameReader::new(input));
        let agreed = hello.read_host_answer(GuestHello::CURRENT)?;
        let mut reader = SocketReader::<HostToGuest>::new(hello.into_frames(), agreed);
        let mut writer = SocketWriter::<GuestToHost>::new(FrameWriter::new(output), agreed);
        for surface_id in [SurfaceId(7), SurfaceId(8)] {
            let requested = SurfaceRequest {
                surface: surface_id,
                size: SurfaceSize {
                    width: NonZeroU32::MIN,
                    height: NonZeroU32::MIN,
                },
                pixels: SurfacePixels::Rgb {
                    format: RgbFormat::Rgba8,
                    alpha: SurfaceAlpha::Opaque,
                },
                primaries: Primaries::Srgb,
                transfer: Transfer::Srgb,
                access: SurfaceAccess::Cpu,
                buffers: NonZeroU8::MIN,
                refresh: RefreshConfig::Variable,
            };
            assert_eq!(
                writer.write_message(GuestMessage::RequestSurface(requested), &[])?,
                SendProgress::AllSent
            );
            let answer = loop {
                let Some(attached) = reader.read()? else {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "host closed before answering RequestSurface",
                    )
                    .into());
                };
                if let HostMessage::Surface(answer) = attached.read {
                    break answer;
                }
            };
            assert_eq!(
                answer,
                SurfaceAnswer {
                    surface: surface_id,
                    outcome: SurfaceOutcome::Refused(SurfaceRefusal::Unavailable),
                }
            );
        }
        return Ok(());
    }
    let (guest, socket) = spawn_guest()?;
    let (app, wakes) = connect_app(socket, |app, process, _| {
        let window = Window::new("surface", APP_ID).size(HOST_SIZE.width, HOST_SIZE.height);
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
        Ok(())
    })?;
    let script = new_script().record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, |pixels| {
        crate::shown::shows(pixels, |shown| {
            shown.graft == crate::shown::GraftShows::BrokenBox
        })
    });
    drop(play(app, script)?);
    finish_guest(guest)
}
