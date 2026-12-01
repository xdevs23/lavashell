// SPDX-License-Identifier: GPL-3.0-only
use super::{HOST_ANIMATION_SPEED, configuration, display, window};
use crate::host::{AospError, AospHost, HostLink, HostScreen};
use crate::native_window::NativeWindow;
use crate::platform::{AospBackend, DisplaySurface, SIDE, TestError};
use crate::settings::HostConfiguration;
use crate::streams::AospStreams;
use crate::tests::warnings;
use lavashell_core::geometry::ScaledViewport;
use lavashell_core::platform::ColorScheme;
use lavashell_core::prelude::{Color, Density, DpExt, Modifier};
use lavashell_core::reactive::State;
use lavashell_core::scene::tree::SceneSnapshot;
use lavashell_core::surface::{SurfaceId, SurfaceState};
use lavashell_draw::PathData;
use lavashell_platform::{
    Attach, Backend, Capability, Connection, Drawn, FrameOutcome, HostFacts, Platform,
    PlatformLinks, PresentFrame, Reattach, RendererBackend, RendererSetup, Reports, StreamTask,
    SurfaceContents, SurfaceRenderer,
};
use lavashell_renderer::SystemFonts;
use lavashell_renderer_vulkan::VulkanWindow;
use lavashell_runtime::view_messages::{self, MessageSender};
use lavashell_runtime::window::Window;
use lavashell_runtime::{App, RunError, SetupError};
use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::panic;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const BACKGROUND: Color = Color::WHITE;

struct DrawingBackend(mpsc::Sender<NativeWindow>);

impl Backend for DrawingBackend {
    type Surface = VulkanWindow;
    type Streams = AospStreams;

    fn shows_scene(&self) -> bool {
        false
    }
}

impl RendererBackend<NativeWindow> for DrawingBackend {
    type Renderer = DrawingRenderer;
    type StartError = Infallible;

    fn start(&self, _: &RendererSetup) -> Result<DrawingRenderer, Infallible> {
        Ok(DrawingRenderer {
            drawn_into: self.0.clone(),
            attached: BTreeMap::new(),
        })
    }
}

struct AttachedWindow {
    window: NativeWindow,
    drawn_at: Option<ScaledViewport>,
}

struct DrawingRenderer {
    drawn_into: mpsc::Sender<NativeWindow>,
    attached: BTreeMap<SurfaceId, AttachedWindow>,
}

#[derive(Debug, thiserror::Error)]
enum DrawingError {
    #[error("the surface {0:?} has no window attached")]
    NoWindow(SurfaceId),
    #[error("the surface {0:?} was attached while it had a window")]
    AttachedTwice(SurfaceId),
}

impl DrawingRenderer {
    fn attached(&self, surface: SurfaceId) -> Result<&AttachedWindow, DrawingError> {
        (self.attached.get(&surface)).ok_or(DrawingError::NoWindow(surface))
    }
}

impl SurfaceRenderer<NativeWindow, VulkanWindow, AospStreams> for DrawingRenderer {
    type Error = DrawingError;
    type DrawError = DrawingError;
    type CommitError = DrawingError;
    type CarriedStreams = ();

    fn attach(&mut self, attach: Attach<NativeWindow, VulkanWindow>) -> Result<(), DrawingError> {
        let attached = AttachedWindow {
            window: attach.control,
            drawn_at: None,
        };
        match self.attached.insert(attach.surface, attached) {
            Some(_replaced) => Err(DrawingError::AttachedTwice(attach.surface)),
            None => Ok(()),
        }
    }

    fn into_reattachments(self) -> Vec<Reattach<NativeWindow, VulkanWindow>> {
        Vec::new()
    }

    fn take_streams(&mut self) {}

    fn adopt_streams(&mut self, (): ()) {}

    fn retire(&mut self, surface: SurfaceId) -> Option<NativeWindow> {
        (self.attached.remove(&surface)).map(|attached| attached.window)
    }

    fn control_mut(&mut self, surface: SurfaceId) -> Option<&mut NativeWindow> {
        (self.attached.get_mut(&surface)).map(|attached| &mut attached.window)
    }

    fn set_outline(&mut self, surface: SurfaceId, _: Option<PathData>) -> Result<(), DrawingError> {
        self.attached(surface).map(|_drawn_without_an_outline| ())
    }

    fn run_on_streams(&mut self, task: StreamTask<AospStreams>) {
        drop(task);
    }

    fn scene_deadline(&self) -> Option<Duration> {
        None
    }

    fn advance_scene(&mut self, _: ScaledViewport, _: Duration) -> Result<(), DrawingError> {
        Ok(())
    }

    fn draw(
        &mut self,
        surface: SurfaceId,
        frame: PresentFrame<'_>,
        _: &SceneSnapshot,
    ) -> Result<Drawn, DrawingError> {
        let attached = (self.attached.get_mut(&surface)).ok_or(DrawingError::NoWindow(surface))?;
        attached.drawn_at = Some(frame.scaled_viewport);
        let _test_reads_no_more_frames = self.drawn_into.send(attached.window.clone());
        Ok(Drawn::unmeasured(FrameOutcome::Shown))
    }

    fn contents(
        &self,
        surface: SurfaceId,
        scaled_viewport: ScaledViewport,
    ) -> Result<SurfaceContents, DrawingError> {
        Ok(
            if self.attached(surface)?.drawn_at == Some(scaled_viewport) {
                SurfaceContents::Current
            } else {
                SurfaceContents::Outdated
            },
        )
    }

    fn commit_state(&mut self, surface: SurfaceId, _: &SurfaceState) -> Result<(), DrawingError> {
        self.attached(surface)
            .map(|_committed_without_a_control| ())
    }

    fn device_lost(&mut self) -> bool {
        false
    }
}

struct DrawnAosp(HostLink);

struct DrawnSetup {
    link: HostLink,
    drawn_into: mpsc::Sender<NativeWindow>,
}

impl Platform for DrawnAosp {
    type Setup = DrawnSetup;
    type Error = AospError;
    type Backend = DrawingBackend;
    type Control = NativeWindow;

    fn connect(DrawnSetup { link, drawn_into }: DrawnSetup) -> Result<Connection<Self>, AospError> {
        Ok(Connection {
            host: HostFacts {
                outputs: vec![link.main_screen()],
                reports_presentation: false,
            },
            clock: link.start_clock()?,
            backend: Some(DrawingBackend(drawn_into)),
            pipeline_cache: None,
            platform: Self(link),
        })
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::new()
    }

    fn serve(self, links: PlatformLinks<NativeWindow, DrawingBackend>) -> Result<(), AospError> {
        let PlatformLinks { reports, requests } = links;
        let Reports {
            view,
            scheduler,
            renderer,
            streams,
            clock,
        } = reports;
        let reports: Reports<NativeWindow, AospBackend> = Reports {
            view,
            scheduler,
            renderer,
            streams,
            clock,
        };
        self.0.serve(PlatformLinks { reports, requests })
    }
}

#[derive(Debug, thiserror::Error)]
enum FirstFrameError {
    #[error("the app of the test could not add a window")]
    Setup(#[from] SetupError),
    #[error("the host of the test failed")]
    Host(#[from] AospError),
    #[error("the run of the test failed")]
    Run(#[from] RunError<DrawnAosp>),
    #[error("the app did not receive the background sent to it")]
    Message(#[from] view_messages::Error),
    #[error("the run ended before it drew into the awaited window")]
    NotDrawn,
    #[error("the warnings of the run could not be recorded")]
    Warnings(#[from] TestError),
    #[error("the run of the test never started")]
    NotRun,
}

struct PhoneActivity {
    host: AospHost,
    screen: HostScreen,
    background: MessageSender<Color>,
    drawn_into: mpsc::Receiver<NativeWindow>,
}

impl PhoneActivity {
    fn configuration() -> HostConfiguration {
        configuration(ColorScheme::Light)
    }

    fn report_unchanged_settings(&self) -> Result<(), FirstFrameError> {
        self.screen.display_changed(display(Density::ONE));
        self.host.configuration_changed(Self::configuration());
        self.host.animation_speed_changed(HOST_ANIMATION_SPEED);
        Ok(self.background.send(BACKGROUND)?)
    }

    fn launch_cold(&self, surface: &DisplaySurface) -> Result<(), FirstFrameError> {
        self.screen.surface_created(window(surface));
        self.report_unchanged_settings()?;
        self.screen.surface_changed();
        self.await_frame_drawn_into(surface)
    }

    fn launch_hot(&self, surface: &DisplaySurface) -> Result<(), FirstFrameError> {
        self.report_unchanged_settings()?;
        self.screen.surface_created(window(surface));
        self.report_unchanged_settings()?;
        self.screen.surface_changed();
        self.await_frame_drawn_into(surface)
    }

    fn await_frame_drawn_into(&self, surface: &DisplaySurface) -> Result<(), FirstFrameError> {
        let awaited = surface.window();
        (self.drawn_into.iter())
            .find(|drawn| drawn.window == awaited)
            .map(|_drawn| ())
            .ok_or(FirstFrameError::NotDrawn)
    }
}

fn run_phone(
    activity: impl FnOnce(&PhoneActivity) -> Result<(), FirstFrameError> + Send + 'static,
) -> Result<(), FirstFrameError> {
    let (host, screen) = AospHost::new(
        display(Density::ONE),
        PhoneActivity::configuration(),
        HOST_ANIMATION_SPEED,
    );
    let mut app = App::new();
    let shown = State::new(BACKGROUND);
    let changed = shown.clone();
    let background = app.on_message(move |color: Color| changed.set(color));
    let phone = Window::new("phone", "test.phone").size(SIDE.dp(), SIDE.dp());
    app.window(phone, move |ui| {
        ui.spacer(
            SIDE.dp(),
            SIDE.dp(),
            Modifier::new().background(shown.get()),
        );
    })?;
    let (drawn_into, drawn) = mpsc::channel();
    let phone_activity = PhoneActivity {
        host: host.clone(),
        screen,
        background,
        drawn_into: drawn,
    };
    let activity_thread = thread::spawn(move || activity(&phone_activity));
    let ran = host.serve(|link| {
        let setup = DrawnSetup { link, drawn_into };
        lavashell_runtime::run::<DrawnAosp>(app, SystemFonts::default(), setup)
    })?;
    let launched = activity_thread
        .join()
        .unwrap_or_else(|panicked| panic::resume_unwind(panicked));
    ran?;
    launched
}

fn warnings_of_phone_run(
    activity: impl FnOnce(&PhoneActivity) -> Result<(), FirstFrameError> + Send + 'static,
) -> Result<Vec<String>, FirstFrameError> {
    let mut ran = None;
    let warned = warnings(|| {
        ran = Some(run_phone(activity));
        Ok(())
    })?;
    ran.ok_or(FirstFrameError::NotRun)??;
    Ok(warned)
}

#[test]
fn a_static_view_is_drawn_into_the_window_of_a_cold_launch_without_a_display_frame()
-> Result<(), FirstFrameError> {
    let warned =
        warnings_of_phone_run(|activity| activity.launch_cold(&DisplaySurface::new(SIDE, SIDE)))?;
    assert_eq!(warned, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_static_view_is_drawn_into_the_new_window_of_a_hot_launch_after_the_last_one_was_destroyed()
-> Result<(), FirstFrameError> {
    let warned = warnings_of_phone_run(|activity| {
        activity.launch_cold(&DisplaySurface::new(SIDE, SIDE))?;
        activity.screen.surface_destroyed();
        activity.launch_hot(&DisplaySurface::new(SIDE, SIDE))
    })?;
    assert_eq!(warned, Vec::<String>::new());
    Ok(())
}
