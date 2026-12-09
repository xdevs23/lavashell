// SPDX-License-Identifier: GPL-3.0-only
use crate::captured_log::capture_warnings;
use crate::guest_side::QUIT;
use crate::shown::{GRAFT_SIZE, HOST_SIZE, HostBackground, PADDING, STRIP_HEIGHT, quit_color};
use crate::{TestError, TestResult};
use lavashell_core::geometry::{Axis, Point};
use lavashell_core::keyboard::{Key, KeyStroke};
use lavashell_core::prelude::{Density, constant};
use lavashell_core::reactive::State;
use lavashell_core::ui::{
    InputFilter, InputModifiers, InputPropagation, Modifier, PointerButton, Ui,
};
use lavashell_core::units::Dp;
use lavashell_core::view::{InputEvent, InputTime};
use lavashell_error_chain::message_chain;
use lavashell_hosting::{GuestDetached, HostedProcess, HostedProcessReport};
use lavashell_hosting_protocol::{FrameReadError, MessageReadError, SocketReadError};
use lavashell_platform::{
    DeviceEvent, InputSerial, KeyAction, KeyboardDevice, PointerDevice, PressState,
};
use lavashell_runtime::window::Window;
use lavashell_runtime::{App, run};
use lavashell_test_fixtures::child_test::{RunningChildTest, spawn_in_child};
use lavashell_test_fixtures::{DOUBLE_PRESS, issued_surface_id};
use lavashell_test_platform::{
    AppWakeSender, AppWakes, FrameInterval, HostBackend, HostScript, RecordedFrame, RecordedFrames,
    ScriptedSetup, TestPlatform, app_wakes, registered_store,
};
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process, waitid};
use std::cell::RefCell;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::Stdio;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub const APP_ID: &str = "test.hosting";
pub const SIXTY_HERTZ: FrameInterval = constant!(FrameInterval::per_second(60));
pub const IN_ACTIVATED_BOX: Point = Point::new(Dp::new(70.0), Dp::new(70.0));
pub const IN_STRIP: Point = Point::new(Dp::new(120.0), Dp::new(135.0));
const KEYBOARD: KeyboardDevice = KeyboardDevice(1);
const POINTER: PointerDevice = PointerDevice(1);
const KEY_Q: u32 = 16;
const KEY_SPACE: u32 = 57;
const KEY_F11: u32 = 87;
const WHEEL: Point = Point::new(Dp::ZERO, Dp::new(24.0));

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GraftRouting {
    Passes,
    StopsUntilStripActivated,
}

pub struct Host {
    pub app: App,
    pub wakes: AppWakes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetachCause {
    PeerExited,
    UnknownFrameKind,
    BadHandshake,
    UnsentInput,
    UnknownSurface,
    Other,
}

impl DetachCause {
    fn of(cause: &GuestDetached) -> Self {
        match cause {
            GuestDetached::Ended => Self::PeerExited,
            GuestDetached::Read(SocketReadError::Message(MessageReadError::Frame(frame))) => {
                match frame {
                    FrameReadError::Read(error)
                        if error.kind() == io::ErrorKind::ConnectionReset =>
                    {
                        Self::PeerExited
                    }
                    FrameReadError::UnknownKind(_) => Self::UnknownFrameKind,
                    _ => Self::Other,
                }
            }
            GuestDetached::Handshake(_) => Self::BadHandshake,
            GuestDetached::UnsentInput(_) => Self::UnsentInput,
            GuestDetached::UnknownSurface(_) => Self::UnknownSurface,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Default)]
pub struct Detaches(Rc<RefCell<Vec<(DetachCause, String)>>>);

impl Detaches {
    pub fn causes(&self) -> Vec<DetachCause> {
        self.0.borrow().iter().map(|(cause, _)| *cause).collect()
    }

    pub fn messages(&self) -> Vec<String> {
        self.0
            .borrow()
            .iter()
            .map(|(_, message)| message.clone())
            .collect()
    }
}

pub fn signal(guest: Pid, signal: Signal) -> impl FnOnce() -> io::Result<()> + Send + 'static {
    move || Ok(kill_process(guest, signal)?)
}

pub fn stop_guest(guest: Pid) -> impl FnOnce() -> io::Result<()> + Send + 'static {
    move || {
        kill_process(guest, Signal::STOP)?;
        let options = WaitIdOptions::STOPPED | WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
        let status = waitid(WaitId::Pid(guest), options)?;
        if !status.is_some_and(|state| state.stopped()) {
            return Err(io::Error::other(
                "the guest process did not enter stopped state",
            ));
        }
        Ok(())
    }
}

pub fn spawn_guest() -> Result<(RunningChildTest, UnixStream), TestError> {
    let (host_end, guest_end) = UnixStream::pair()?;
    let guest = spawn_in_child(|command| command.stdin(Stdio::from(OwnedFd::from(guest_end))))?;
    Ok((guest, host_end))
}

fn observe_guest(
    wakes: AppWakeSender,
    detaches: Detaches,
) -> impl FnMut(HostedProcessReport<'_>) + 'static {
    move |report| match report {
        HostedProcessReport::SceneArrived(_)
        | HostedProcessReport::AccessibilityArrived(_)
        | HostedProcessReport::SurfaceUpdated(_) => {
            wakes.wake();
        }
        HostedProcessReport::Detached(cause) => {
            (detaches.0.borrow_mut()).push((DetachCause::of(cause), message_chain(cause)));
            wakes.end();
        }
    }
}

pub fn host_app(socket: UnixStream, routing: GraftRouting) -> Result<(Host, Detaches), TestError> {
    let (host, detaches, f11_seen) = host_app_observing_f11(socket, routing)?;
    drop(f11_seen);
    Ok((host, detaches))
}

pub fn host_app_observing_f11(
    socket: UnixStream,
    routing: GraftRouting,
) -> Result<(Host, Detaches, Arc<AtomicBool>), TestError> {
    let (waking, wakes) = app_wakes();
    let detaches = Detaches::default();
    let f11_seen = Arc::new(AtomicBool::new(false));
    let mut app = App::new().facts(lavashell_test_fixtures::facts());
    let observer = observe_guest(waking.clone(), detaches.clone());
    let process = HostedProcess::connect(&app.hosted_views(), socket, observer)?;
    let look = HostLook::new(routing, waking, Arc::clone(&f11_seen));
    app.window(window(), move |ui| {
        look.compose(ui, |ui| process.graft(ui, GRAFT_SIZE, Modifier::new()));
    })?;
    Ok((Host { app, wakes }, detaches, f11_seen))
}

pub fn reference_app(mut compose_guest: impl FnMut(&mut Ui) + 'static) -> Result<Host, TestError> {
    let (waking, wakes) = app_wakes();
    let mut app = App::new().facts(lavashell_test_fixtures::facts());
    let look = HostLook::new(
        GraftRouting::Passes,
        waking,
        Arc::new(AtomicBool::new(false)),
    );
    app.window(window(), move |ui| look.compose(ui, &mut compose_guest))?;
    Ok(Host { app, wakes })
}

fn window() -> Window {
    Window::new("hosting", APP_ID).size(HOST_SIZE.width, HOST_SIZE.height)
}

struct HostLook {
    background: State<HostBackground>,
    intercepted: State<bool>,
    blocking: State<bool>,
    wakes: AppWakeSender,
    f11_seen: Arc<AtomicBool>,
}

impl HostLook {
    fn new(routing: GraftRouting, wakes: AppWakeSender, f11_seen: Arc<AtomicBool>) -> Self {
        Self {
            background: State::new(HostBackground::Untouched),
            intercepted: State::new(false),
            blocking: State::new(routing == GraftRouting::StopsUntilStripActivated),
            wakes,
            f11_seen,
        }
    }

    fn compose(&self, ui: &mut Ui, graft: impl FnOnce(&mut Ui)) {
        let intercepting = self.intercepted.clone();
        let claims_quit = InputFilter::default().intercept(move |event| {
            let quit = matches!(event, InputEvent::Shortcut(shortcut) if *shortcut == QUIT);
            if quit {
                intercepting.set(true);
            }
            quit
        });
        let (keys, key_wakes, f11_seen) = (
            self.background.clone(),
            self.wakes.clone(),
            Arc::clone(&self.f11_seen),
        );
        let (wheels, wheel_wakes) = (self.background.clone(), self.wakes.clone());
        let root = Modifier::new()
            .size(HOST_SIZE.width, HOST_SIZE.height)
            .background(self.background.get().color())
            .padding(PADDING)
            .input_propagation(InputPropagation::Pass(claims_quit))
            .on_key(move |shortcut| {
                let function_key = shortcut.key == Key::F11;
                if function_key {
                    f11_seen.store(true, Ordering::SeqCst);
                }
                keys.set(if function_key {
                    HostBackground::AfterFunctionKey
                } else {
                    HostBackground::AfterOtherKey
                });
                key_wakes.wake();
                function_key
            })
            .on_scroll(move |_| {
                wheels.set(HostBackground::AfterWheel);
                wheel_wakes.wake();
            });
        let routing = if self.blocking.get() {
            InputPropagation::Stop
        } else {
            InputPropagation::default()
        };
        let unblocking = self.blocking.clone();
        let strip = Modifier::new()
            .background(quit_color(self.intercepted.get()))
            .focusable(true)
            .on_activate(move |_| unblocking.set(false));
        ui.layout(Axis::Vertical, root, move |ui| {
            ui.layout(
                Axis::Vertical,
                Modifier::new().input_propagation(routing),
                graft,
            );
            ui.spacer(GRAFT_SIZE.width, STRIP_HEIGHT, strip);
        });
    }
}

pub fn play(app: App, script: HostScript) -> Result<RecordedFrames, TestError> {
    capture_warnings()?;
    let (ran, frames) = script.serve(|host| {
        run::<TestPlatform<HostBackend>>(app, registered_store(), |registered| ScriptedSetup {
            host,
            registered,
        })
    });
    ran?;
    Ok(frames?)
}

pub fn last_frame(frames: &RecordedFrames) -> Result<&RecordedFrame, TestError> {
    frames.of_window(APP_ID).last().ok_or(TestError::NoFrame)
}

pub trait ScriptedInput: Sized {
    fn enter_pointer(self, at: Point) -> Result<Self, TestError>;
    fn click(self, at: Point, nth: u32) -> Result<Self, TestError>;
    fn press_key(self, code: u32, key: Key, serial: u64) -> Self;
    fn press_space(self, serial: u64) -> Self;
    fn press_f11(self, serial: u64) -> Self;
    fn press_quit(self, serial: u64) -> Self;
    fn scroll_wheel(self, at: Point) -> Result<Self, TestError>;
}

impl ScriptedInput for HostScript {
    fn enter_pointer(self, at: Point) -> Result<Self, TestError> {
        Ok(self.report(DeviceEvent::PointerEnter {
            pointer: POINTER,
            surface: issued_surface_id(0)?,
            at,
        }))
    }

    fn click(self, at: Point, nth: u32) -> Result<Self, TestError> {
        let button = |state| DeviceEvent::Button {
            pointer: POINTER,
            button: PointerButton::Primary,
            state,
            at,
            time: InputTime(DOUBLE_PRESS.saturating_mul(2 * nth)),
            serial: InputSerial(u64::from(nth)),
        };
        Ok(self
            .enter_pointer(at)?
            .report(button(PressState::Pressed))
            .report(button(PressState::Released)))
    }

    fn press_key(self, code: u32, key: Key, serial: u64) -> Self {
        let stroke = || KeyStroke {
            key: Some(key),
            text: None,
        };
        let key_event = |action| DeviceEvent::Key {
            keyboard: KEYBOARD,
            code,
            stroke: stroke(),
            action,
        };
        self.focus_keyboard(KEYBOARD, APP_ID)
            .report(key_event(KeyAction::Pressed(InputSerial(serial))))
            .report(key_event(KeyAction::Released))
    }

    fn press_space(self, serial: u64) -> Self {
        self.press_key(KEY_SPACE, Key::Space, serial)
    }

    fn press_f11(self, serial: u64) -> Self {
        self.press_key(KEY_F11, Key::F11, serial)
    }

    fn press_quit(self, serial: u64) -> Self {
        let modifiers = |control| DeviceEvent::Modifiers {
            keyboard: KEYBOARD,
            modifiers: InputModifiers {
                control,
                shift: false,
                alt: false,
            },
        };
        self.focus_keyboard(KEYBOARD, APP_ID)
            .report(modifiers(true))
            .press_key(KEY_Q, QUIT.key, serial)
            .report(modifiers(false))
    }

    fn scroll_wheel(self, at: Point) -> Result<Self, TestError> {
        Ok(self.enter_pointer(at)?.report(DeviceEvent::Axis {
            pointer: POINTER,
            at,
            delta: WHEEL,
        }))
    }
}

pub fn new_script() -> HostScript {
    HostScript::new(Density::ONE)
}

pub fn finish_guest(guest: RunningChildTest) -> TestResult {
    Ok(guest.finish()?)
}
