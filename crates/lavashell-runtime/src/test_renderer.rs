// SPDX-License-Identifier: GPL-3.0-only

use crate::controls_actor::{ControlsError, SurfaceControlTable};
use lavashell_core::geometry::ScaledViewport;
use lavashell_core::scene::tree::SceneSnapshot;
use lavashell_core::surface::{SurfaceId, SurfaceState};
use lavashell_draw::PathData;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_platform::{
    Attach, Backend, CacheStorage, CommitOutcome, Drawn, FrameOutcome, PresentFrame, Reattach,
    RendererBackend, RendererSetup, RendererStart, StreamTask, SurfaceContents, SurfaceControl,
    SurfaceRenderer,
};
use lavashell_renderer::Painter;
use lavashell_store::Store;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeviceLoss {
    WhileDrawing(u64),
    AfterFinishing(u64),
}

#[derive(Default)]
pub(crate) struct TestBackend {
    start_notice: Option<mpsc::Sender<RendererStart>>,
    cache_store_notice: Option<mpsc::Sender<Option<CacheStorage>>>,
    device_losses: Vec<DeviceLoss>,
    started_devices: Cell<usize>,
    entries_after_retire: Option<mpsc::Sender<usize>>,
    registers_effects_twice: bool,
}

impl TestBackend {
    pub(crate) fn noticing_start(start_notice: mpsc::Sender<RendererStart>) -> Self {
        Self {
            start_notice: Some(start_notice),
            ..Self::default()
        }
    }

    pub(crate) fn noticing_cache_store(
        cache_store_notice: mpsc::Sender<Option<CacheStorage>>,
    ) -> Self {
        Self {
            cache_store_notice: Some(cache_store_notice),
            ..Self::default()
        }
    }

    pub(crate) fn losing_devices(
        losses: impl IntoIterator<Item = DeviceLoss>,
        start_notice: mpsc::Sender<RendererStart>,
    ) -> Self {
        Self {
            start_notice: Some(start_notice),
            device_losses: losses.into_iter().collect(),
            ..Self::default()
        }
    }

    pub(crate) fn registering_effects_twice() -> Self {
        Self {
            registers_effects_twice: true,
            ..Self::default()
        }
    }

    pub(crate) fn counting_surface_entries(entries_after_retire: mpsc::Sender<usize>) -> Self {
        Self {
            entries_after_retire: Some(entries_after_retire),
            ..Self::default()
        }
    }
}

impl Backend for TestBackend {
    type Surface = ();
    type Streams = ();

    fn shows_scene(&self) -> bool {
        false
    }
}

impl<C: SurfaceControl> RendererBackend<C> for TestBackend {
    type Renderer = TestRenderer<C>;
    type StartError = lavashell_renderer::Error;

    fn start(
        &self,
        setup: &RendererSetup,
        start: RendererStart,
    ) -> Result<TestRenderer<C>, lavashell_renderer::Error> {
        let mut registered = Store::default();
        lavashell_renderer::register::register(&mut registered);
        if self.registers_effects_twice {
            lavashell_renderer::register::register(&mut registered);
        }
        let painter = setup.painter(&registered)?;
        if let Some(notice) = &self.start_notice {
            let _test_gone = notice.send(start);
        }
        if let Some(notice) = &self.cache_store_notice {
            let _test_gone = notice.send(setup.cache_store.clone());
        }
        let device = self.started_devices.get();
        self.started_devices.set(device + 1);
        Ok(TestRenderer {
            painter,
            controls: SurfaceControlTable::default(),
            ever_attached: BTreeSet::new(),
            appearances: BTreeMap::new(),
            drawn: BTreeMap::new(),
            device_loss: self.device_losses.get(device).copied(),
            device_lost: false,
            finished_frames: 0,
            entries_after_retire: self.entries_after_retire.clone(),
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum TestRendererError<E> {
    #[error("the test renderer could not reach a surface")]
    Surface(#[from] ControlsError<E>),
    #[error("the test renderer lost the device it draws on")]
    DeviceLost,
}

impl<E: NamesNextStep> NamesNextStep for TestRendererError<E> {
    fn next_step(&self) -> NextStep {
        match self {
            Self::Surface(error) => error.next_step(),
            Self::DeviceLost => NextStep::ReportTheFailure,
        }
    }
}

pub(crate) struct TestRenderer<C> {
    painter: Painter,
    controls: SurfaceControlTable<C>,
    ever_attached: BTreeSet<SurfaceId>,
    appearances: BTreeMap<SurfaceId, Reattach<(), ()>>,
    drawn: BTreeMap<SurfaceId, ScaledViewport>,
    device_loss: Option<DeviceLoss>,
    device_lost: bool,
    finished_frames: u64,
    entries_after_retire: Option<mpsc::Sender<usize>>,
}

impl<C: SurfaceControl> TestRenderer<C> {
    fn surface_entries(&mut self) -> usize {
        let controls = (self.ever_attached.iter())
            .filter(|&&surface| self.controls.attached_control(surface).is_ok())
            .count();
        controls + self.appearances.len() + self.drawn.len()
    }

    fn require_device(&self) -> Result<(), TestRendererError<C::Error>> {
        if self.device_lost {
            return Err(TestRendererError::DeviceLost);
        }
        Ok(())
    }
}

impl<C: SurfaceControl> SurfaceRenderer<C, (), ()> for TestRenderer<C> {
    type Error = TestRendererError<C::Error>;
    type DrawError = TestRendererError<C::Error>;
    type CommitError = ControlsError<C::Error>;
    type CarriedStreams = ();

    fn attach(&mut self, attach: Attach<C, ()>) -> Result<(), TestRendererError<C::Error>> {
        let Attach {
            surface,
            window,
            alpha,
            output,
            hdr_metadata,
            control,
        } = attach;
        self.controls.attach(surface, control)?;
        let _attached_before = self.ever_attached.insert(surface);
        let appearance = Reattach {
            attach: Attach {
                surface,
                window,
                alpha,
                output,
                hdr_metadata,
                control: (),
            },
            outline: None,
        };
        let _first_appearance = self.appearances.insert(surface, appearance);
        Ok(())
    }

    fn into_reattachments(mut self) -> Vec<Reattach<C, ()>> {
        (self.appearances.into_values())
            .filter_map(|Reattach { attach, outline }| {
                let control = self.controls.retire(attach.surface)?;
                let attach = Attach {
                    surface: attach.surface,
                    window: attach.window,
                    alpha: attach.alpha,
                    output: attach.output,
                    hdr_metadata: attach.hdr_metadata,
                    control,
                };
                Some(Reattach { attach, outline })
            })
            .collect()
    }

    fn take_streams(&mut self) {}

    fn adopt_streams(&mut self, (): ()) {}

    fn retire(&mut self, surface: SurfaceId) -> Option<C> {
        let _last_drawn_viewport = self.drawn.remove(&surface);
        let _retired_appearance = self.appearances.remove(&surface);
        let control = self.controls.retire(surface);
        if let Some(sender) = self.entries_after_retire.clone() {
            let _test_gone = sender.send(self.surface_entries());
        }
        control
    }

    fn control_mut(&mut self, surface: SurfaceId) -> Option<&mut C> {
        self.controls.attached_control(surface).ok()
    }

    fn set_outline(
        &mut self,
        surface: SurfaceId,
        outline: Option<PathData>,
    ) -> Result<(), TestRendererError<C::Error>> {
        let _surface_is_attached = self.controls.attached_control(surface)?;
        if let Some(appearance) = self.appearances.get_mut(&surface) {
            appearance.outline = outline;
        }
        Ok(())
    }

    fn run_on_streams(&mut self, task: StreamTask<()>) {
        task(&mut (), &self.painter);
    }

    fn scene_deadline(&self) -> Option<Duration> {
        None
    }

    fn advance_scene(
        &mut self,
        _: ScaledViewport,
        _: Duration,
    ) -> Result<(), TestRendererError<C::Error>> {
        self.require_device()
    }

    fn draw(
        &mut self,
        surface: SurfaceId,
        frame: PresentFrame<'_>,
        _: &SceneSnapshot,
    ) -> Result<Drawn, TestRendererError<C::Error>> {
        let control = self.controls.attached_control(surface)?;
        control.prepare(&frame).map_err(ControlsError::Control)?;
        let drawing = self.finished_frames + 1;
        self.device_lost |= self.device_loss == Some(DeviceLoss::WhileDrawing(drawing));
        self.require_device()?;
        let _earlier_viewport = self.drawn.insert(surface, frame.scaled_viewport);
        self.finished_frames = drawing;
        self.device_lost = self.device_loss == Some(DeviceLoss::AfterFinishing(drawing));
        Ok(Drawn::unmeasured(FrameOutcome::Shown))
    }

    fn contents(
        &self,
        surface: SurfaceId,
        viewport: ScaledViewport,
    ) -> Result<SurfaceContents, TestRendererError<C::Error>> {
        Ok(if self.drawn.get(&surface) == Some(&viewport) {
            SurfaceContents::Current
        } else {
            SurfaceContents::Outdated
        })
    }

    fn commit_state(
        &mut self,
        surface: SurfaceId,
        state: &SurfaceState,
    ) -> Result<CommitOutcome, ControlsError<C::Error>> {
        self.controls.commit_state(surface, state)
    }

    fn device_lost_after_a_finished_frame(&mut self) -> bool {
        self.device_lost && self.finished_frames > 0
    }
}
