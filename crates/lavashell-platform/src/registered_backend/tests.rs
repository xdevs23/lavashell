// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::{PlatformLinks, SurfaceAlpha, SurfaceAttachment};
use lavashell_actor::{Closed, Outlet};
use lavashell_core::frame::RenderStats;
use lavashell_core::output::OutputRequest;
use lavashell_core::prelude::{FrameTime, PixelScale, Viewport};
use lavashell_enum_values::enum_with_values;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_renderer::skia;
use lavashell_renderer::{DamageMode, Fonts, FrameTiming};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use std::collections::BTreeMap;
use std::convert::Infallible;
use std::sync::mpsc::{self, SendError};

struct UnreachableWindow;

impl HasDisplayHandle for UnreachableWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::NotSupported)
    }
}

impl HasWindowHandle for UnreachableWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Err(HandleError::NotSupported)
    }
}

// SAFETY: The renderer under test takes only an `Arc<dyn NativeWindow>`, and the trait is unsafe. This window hands out
// no handle at all, so no surface or display has to stay valid.
unsafe impl NativeWindow for UnreachableWindow {}

#[derive(Debug, thiserror::Error)]
#[error("the test buffer is lost")]
struct BufferLost;

impl NamesNextStep for BufferLost {
    fn next_step(&self) -> NextStep {
        NextStep::FreeGpuMemory
    }
}

struct CountingControl {
    received: u32,
}

impl SurfaceControl for CountingControl {
    type Error = BufferLost;
    type Message = u32;

    fn receive(&mut self, message: u32) {
        self.received += message;
    }

    fn commit_state(&mut self, _: &SurfaceState) -> Result<(), BufferLost> {
        Err(BufferLost)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("skia cannot allocate the raster surface of the test")]
struct RasterSurfaceMissing;

enum_with_values! {
    #[derive(Debug, PartialEq)]
    enum Hook {
        Prepare,
        BeforePresent,
        Painted,
        AfterPresent,
        CommitState,
    }

    const ALL;
}

struct RecordingControl {
    reached: Vec<Hook>,
    presented_at: Duration,
}

impl SurfaceControl for RecordingControl {
    type Error = BufferLost;
    type Message = Infallible;

    fn receive(&mut self, message: Infallible) {
        match message {}
    }

    fn presentation_time(&self, _: &FrameTime) -> Option<Duration> {
        Some(self.presented_at)
    }

    fn prepare(&mut self, _: &PresentFrame) -> Result<(), BufferLost> {
        self.reached.push(Hook::Prepare);
        Ok(())
    }

    fn before_present(&mut self, _: &PresentFrame) {
        self.reached.push(Hook::BeforePresent);
    }

    fn painted(&mut self, _: &PresentFrame, _: &Canvas) -> Result<(), BufferLost> {
        self.reached.push(Hook::Painted);
        Ok(())
    }

    fn after_present(&mut self, _: FrameOutcome) {
        self.reached.push(Hook::AfterPresent);
    }

    fn commit_state(&mut self, _: &SurfaceState) -> Result<(), BufferLost> {
        self.reached.push(Hook::CommitState);
        Ok(())
    }
}

struct ControlsOnlyRenderer<C> {
    attached: BTreeMap<SurfaceId, Attach<C, Arc<dyn NativeWindow>>>,
}

impl<C: SurfaceControl> SurfaceRenderer<C, Arc<dyn NativeWindow>, ()> for ControlsOnlyRenderer<C> {
    type Error = BufferLost;
    type DrawError = BufferLost;
    type CommitError = C::Error;

    fn text_rendering(&self) -> TextRendering {
        TextRendering::default()
    }

    fn attach(&mut self, attach: Attach<C, Arc<dyn NativeWindow>>) -> Result<(), BufferLost> {
        let _replaced_attach_is_not_needed = self.attached.insert(attach.surface, attach);
        Ok(())
    }

    fn into_reattachments(self) -> Vec<Reattach<C, Arc<dyn NativeWindow>>> {
        (self.attached.into_values())
            .map(|attach| Reattach {
                attach,
                outline: None,
            })
            .collect()
    }

    fn carry_over_streams(&mut self, _: &mut Self) {}

    fn retire(&mut self, surface: SurfaceId) -> Option<C> {
        (self.attached.remove(&surface)).map(|attach| attach.control)
    }

    fn control_mut(&mut self, surface: SurfaceId) -> Option<&mut C> {
        (self.attached.get_mut(&surface)).map(|attach| &mut attach.control)
    }

    fn set_outline(&mut self, _: SurfaceId, _: Option<Path>) -> Result<(), BufferLost> {
        Ok(())
    }

    fn run_on_streams(&mut self, _: StreamTask<()>) {}

    fn scene_deadline(&self) -> Option<Duration> {
        None
    }

    fn advance_scene(&mut self, _: ScaledViewport, _: Duration) -> Result<(), BufferLost> {
        Ok(())
    }

    fn draw(
        &mut self,
        _: SurfaceId,
        _: PresentFrame<'_>,
        _: &SceneSnapshot,
    ) -> Result<Drawn, BufferLost> {
        Ok(Drawn {
            outcome: FrameOutcome::Shown,
            stats: RenderStats::default(),
            gpu: None,
            output: None,
            scene_generation: None,
        })
    }

    fn contents(&self, _: SurfaceId, _: ScaledViewport) -> Result<SurfaceContents, BufferLost> {
        Ok(SurfaceContents::Current)
    }

    fn commit_state(&mut self, surface: SurfaceId, state: &SurfaceState) -> Result<(), C::Error> {
        (self.attached.get_mut(&surface))
            .map_or(Ok(()), |attach| attach.control.commit_state(state))
    }

    fn device_lost(&mut self) -> bool {
        false
    }
}

struct ControlsOnlyBackend;

impl Backend for ControlsOnlyBackend {
    type Surface = Arc<dyn NativeWindow>;
    type Streams = ();
}

impl RendererBackend for ControlsOnlyBackend {
    type Renderer<C: SurfaceControl> = ControlsOnlyRenderer<C>;
    type StartError = BufferLost;

    fn shows_scene(&self) -> bool {
        false
    }

    fn start<C: SurfaceControl>(
        &self,
        _: &RendererSetup,
    ) -> Result<ControlsOnlyRenderer<C>, BufferLost> {
        Ok(ControlsOnlyRenderer {
            attached: BTreeMap::new(),
        })
    }
}

fn started<C: SurfaceControl>() -> Result<RegisteredRenderer<C>, RendererFailure> {
    let setup = RendererSetup {
        fonts: Fonts::new(),
        painter: None,
        frame_timing: FrameTiming::Off,
        damage: DamageMode::Tracked,
    };
    RegisteredBackend::new(ControlsOnlyBackend, |window| window).start(&setup)
}

fn attach(surface: SurfaceId) -> Attach<CountingControl, Arc<dyn NativeWindow>> {
    Attach {
        surface,
        window: Arc::new(UnreachableWindow),
        alpha: SurfaceAlpha::Opaque,
        output: OutputRequest::default(),
        hdr_metadata: None,
        control: CountingControl { received: 0 },
    }
}

#[test]
fn the_control_of_an_attached_surface_comes_back_as_its_own_type() -> Result<(), RendererFailure> {
    let surface = SurfaceId::numbered(1);
    let mut renderer = started()?;
    renderer.attach(attach(surface))?;

    if let Some(control) = renderer.control_mut(surface) {
        control.receive(3);
    }

    assert_eq!(
        renderer.retire(surface).map(|control| control.received),
        Some(3)
    );
    Ok(())
}

#[test]
fn a_lost_renderer_hands_back_each_surface_with_its_control() -> Result<(), RendererFailure> {
    let surface = SurfaceId::numbered(1);
    let mut renderer = started()?;
    renderer.attach(attach(surface))?;
    if let Some(control) = renderer.control_mut(surface) {
        control.receive(3);
    }

    let reattached: Vec<_> = (renderer.into_reattachments().into_iter())
        .map(|Reattach { attach, .. }| (attach.surface, attach.control.received))
        .collect();

    assert_eq!(reattached, [(surface, 3)]);
    Ok(())
}

#[test]
fn a_failed_control_returns_its_next_step_through_the_renderer() -> Result<(), RendererFailure> {
    let surface = SurfaceId::numbered(1);
    let mut renderer = started()?;
    renderer.attach(attach(surface))?;

    let failure = renderer
        .commit_state(surface, &SurfaceState::default())
        .err();

    assert_eq!(
        failure.as_ref().map(NamesNextStep::next_step),
        Some(NextStep::FreeGpuMemory)
    );
    assert_eq!(
        failure.map(|failure| failure.to_string()).as_deref(),
        Some("the test buffer is lost")
    );
    Ok(())
}

#[test]
fn the_registered_renderer_delivers_a_message_of_a_display_to_its_control()
-> Result<(), RendererFailure> {
    let surface = SurfaceId::numbered(1);
    let (attached, attachments) = mpsc::channel();
    let mut reports = PlatformLinks::discarding_reports().reports;
    reports.renderer = Outlet::new(move |attachment| {
        (attached.send(attachment)).map_err(|SendError(_unreceived)| Closed)
    });
    let reports = erase_controls_in::<CountingControl>(reports);
    let mut renderer = started::<AnyControl>()?;

    reports.attach(SurfaceAttachment::Attach(Box::new(attach(surface))));
    reports.attach(SurfaceAttachment::Control {
        surface,
        message: 3,
    });
    reports.attach(SurfaceAttachment::Detach(surface));
    drop(reports);
    let mut retired = None;
    for attachment in attachments {
        match attachment {
            SurfaceAttachment::Attach(attach) => renderer.attach(*attach)?,
            SurfaceAttachment::Control { surface, message } => {
                if let Some(control) = renderer.control_mut(surface) {
                    control.receive(message);
                }
            }
            SurfaceAttachment::Detach(surface) => retired = renderer.retire(surface),
        }
    }

    let erased_once = (retired.map(|AnyControl(erased)| erased.into_any()))
        .and_then(|erased| erased.downcast::<Erased<CountingControl>>().ok());
    assert_eq!(erased_once.map(|erased| erased.control.received), Some(3));
    Ok(())
}

#[test]
fn a_message_of_a_display_for_a_surface_without_a_control_reaches_the_renderer() {
    let surface = SurfaceId::numbered(1);
    let (forwarded, attachments) = mpsc::channel();
    let mut reports = PlatformLinks::discarding_reports().reports;
    reports.renderer = Outlet::new(move |attachment| {
        (forwarded.send(attachment)).map_err(|SendError(_unreceived)| Closed)
    });
    let reports = erase_controls_in::<CountingControl>(reports);

    reports.attach(SurfaceAttachment::Control {
        surface,
        message: 3,
    });
    drop(reports);

    assert!(matches!(
        attachments.iter().collect::<Vec<_>>().as_slice(),
        [SurfaceAttachment::Control { surface: reached, .. }] if *reached == surface
    ));
}

#[test]
fn every_hook_of_an_erased_control_reaches_the_control() -> Result<(), RasterSurfaceMissing> {
    let state = SurfaceState::default();
    let frame = PresentFrame {
        time: FrameTime::default(),
        scaled_viewport: ScaledViewport {
            viewport: Viewport::default(),
            scale: PixelScale::SQUARE,
        },
        present_at: None,
        state: &state,
    };
    let mut raster = skia::surfaces::raster_n32_premul((1, 1)).ok_or(RasterSurfaceMissing)?;
    let presented_at = Duration::from_millis(16);
    let mut control = AnyControl::new(RecordingControl {
        reached: Vec::new(),
        presented_at,
    });

    let presentation_time = control.presentation_time(&FrameTime::default());
    let called = Hook::ALL.map(|hook| match hook {
        Hook::Prepare => control.prepare(&frame),
        Hook::BeforePresent => {
            control.before_present(&frame);
            Ok(())
        }
        Hook::Painted => control.painted(&frame, raster.canvas()),
        Hook::AfterPresent => {
            control.after_present(FrameOutcome::Shown);
            Ok(())
        }
        Hook::CommitState => control.commit_state(&state),
    });

    assert_eq!(presentation_time, Some(presented_at));
    assert!(called.iter().all(Result::is_ok));
    assert_eq!(
        (control.into_inner::<RecordingControl>()).map(|control| control.reached),
        Some(Vec::from(Hook::ALL))
    );
    Ok(())
}
