// SPDX-License-Identifier: GPL-3.0-only
use crate::builder_actor::BuilderActor;
use crate::choreographer_actor::{ChoreographerActor, ChoreographerInput};
use crate::scene_item::{SceneChange, SceneItem};
use crate::scheduler::FrameSequence;
use crate::stoppable_actor::{StoppableActor, log_ended_before_stop_request};
use crate::surface_slots::{BuiltSurface, SurfaceSlots};
use lavashell_actor::{
    Actor, ActorHome, Clock, Closed, DeliveringSender, JoinAttempt, JoinError, Spawned, mailbox_on,
};
use lavashell_core::scene::tree::{ApplyError, Change, NamespaceId};
use lavashell_core::scene::{ChangeSink, SinkId};
use lavashell_core::surface::{SurfaceChange, SurfaceId, SurfaceState};
use lavashell_core::view::View;
use lavashell_error_chain::message_chain;
use lavashell_platform::{FrameWorkHints, FrameWorkThread};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

mod error;

pub use error::Error;

#[derive(Clone, Copy, Debug)]
pub enum BuilderReport {
    Built {
        surface: SurfaceId,
        sequence: Option<FrameSequence>,
    },
    StateChanged {
        surface: SurfaceId,
    },
    Restart {
        surface: SurfaceId,
        error: ApplyError,
    },
}

pub type BuilderObserver = Box<dyn FnMut(BuilderReport) -> Result<(), Closed> + Send>;

pub struct ScenePipeline {
    choreographer: DeliveringSender<ChoreographerInput>,
    sinks: BTreeMap<SurfaceId, SinkState>,
    slots: Arc<SurfaceSlots>,
    threads: Vec<FrameWorkThread>,
    run: Run,
}

enum Run {
    Running {
        choreographer: PartRun<ChoreographerActor>,
        builder: PartRun<BuilderActor>,
    },
    Ended(Result<(), Arc<Error>>),
}

enum PartRun<A: Actor> {
    Running(Spawned<A>),
    Ended(Result<(), JoinError<A::Error>>),
}

pub struct SceneSink<'a> {
    surface: SurfaceId,
    end: Option<FrameSequence>,
    state: &'a mut SinkState,
    choreographer: &'a DeliveringSender<ChoreographerInput>,
}

pub(crate) struct GraftedSink<'a> {
    surface: SurfaceId,
    namespace: NamespaceId,
    id: SinkId,
    state: &'a mut SinkState,
    choreographer: &'a DeliveringSender<ChoreographerInput>,
}

#[derive(Default)]
struct SinkState {
    id: SinkId,
    any_frame_ended: bool,
    surface: SurfaceState,
    open: OpenFrame,
    grafted: BTreeMap<NamespaceId, SinkId>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum OpenFrame {
    #[default]
    WithoutState,
    WithState,
    AwaitingScene,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameStatus {
    Ended,
    Open,
}

impl ScenePipeline {
    pub fn start(
        home: &ActorHome,
        observer: BuilderObserver,
        clock: &dyn Clock,
    ) -> Result<Self, Error> {
        Self::start_with_hints(home, observer, clock, None)
    }

    pub(crate) fn start_with_hints(
        home: &ActorHome,
        observer: BuilderObserver,
        clock: &dyn Clock,
        frame_work_hints: Option<&Arc<dyn FrameWorkHints>>,
    ) -> Result<Self, Error> {
        let (choreographer, choreographer_inbox) = mailbox_on(clock);
        let (builder, builder_inbox) = mailbox_on(clock);
        let intake = choreographer_inbox.intake();
        let choreographer_hints = frame_work_hints.cloned();
        let (choreographer_actor, choreographer_thread) = home
            .spawn_with("choreographer", choreographer_inbox, move || {
                let thread = choreographer_hints
                    .as_ref()
                    .and_then(|hints| hints.current_thread());
                Ok((ChoreographerActor::new(builder, intake), thread))
            })
            .map_err(Error::StartChoreographer)?;
        let slots = Arc::new(SurfaceSlots::default());
        let (built, requesting) = (Arc::clone(&slots), choreographer.clone());
        let builder_hints = frame_work_hints.cloned();
        let spawned = home.spawn_with("scene builder", builder_inbox, move || {
            let thread = builder_hints
                .as_ref()
                .and_then(|hints| hints.current_thread());
            Ok((BuilderActor::new(built, requesting, observer), thread))
        });
        let (builder_actor, builder_thread) = match spawned {
            Ok(started) => started,
            Err(error) => {
                drop(choreographer);
                return Err(Error::StartBuilder(error));
            }
        };
        let threads = choreographer_thread
            .into_iter()
            .chain(builder_thread)
            .collect();
        Ok(Self {
            choreographer: home.delivering(choreographer),
            sinks: BTreeMap::new(),
            slots,
            threads,
            run: Run::Running {
                choreographer: PartRun::Running(choreographer_actor),
                builder: PartRun::Running(builder_actor),
            },
        })
    }

    #[must_use]
    pub(crate) fn threads(&self) -> &[FrameWorkThread] {
        &self.threads
    }

    pub fn sink(&mut self, surface: SurfaceId, end: Option<FrameSequence>) -> SceneSink<'_> {
        SceneSink {
            surface,
            end,
            state: self.sinks.entry(surface).or_default(),
            choreographer: &self.choreographer,
        }
    }

    pub(crate) fn remove_ungrafted_namespaces(
        &mut self,
        surface: SurfaceId,
        grafted: &BTreeSet<NamespaceId>,
    ) -> Result<(), Closed> {
        let Some(state) = self.sinks.get_mut(&surface) else {
            return Ok(());
        };
        let ungrafted: Vec<NamespaceId> = (state.grafted.keys().copied())
            .filter(|namespace| !grafted.contains(namespace))
            .collect();
        state
            .grafted
            .retain(|namespace, _| grafted.contains(namespace));
        for namespace in ungrafted {
            let removed = SceneItem::Scene(SceneChange::RemoveNamespace(namespace));
            self.choreographer
                .send(ChoreographerInput::change(surface, removed))?;
        }
        Ok(())
    }

    pub(crate) fn grafted_sink(
        &mut self,
        surface: SurfaceId,
        namespace: NamespaceId,
    ) -> Option<GraftedSink<'_>> {
        let state = self.sinks.get_mut(&surface)?;
        let id = state.grafted.get(&namespace)?.clone();
        Some(GraftedSink {
            surface,
            namespace,
            id,
            state,
            choreographer: &self.choreographer,
        })
    }

    pub fn restart_view(&mut self, surface: SurfaceId, view: &mut View, error: &ApplyError) {
        log::warn!(
            "a frame did not fit the built scene. The next frame sends the whole scene: {}",
            message_chain(error)
        );
        if let Some(sink) = self.sinks.get_mut(&surface) {
            sink.id = SinkId::default();
        }
        view.invalidate();
    }

    #[must_use]
    pub fn built(&self, surface: SurfaceId) -> Arc<BuiltSurface> {
        self.slots.read(surface)
    }

    pub fn retire(&mut self, surface: SurfaceId) -> Result<(), Closed> {
        let _retired_sink = self.sinks.remove(&surface);
        self.choreographer.send(ChoreographerInput::Retire(surface))
    }
}

impl ScenePipeline {
    pub fn request_stop(&mut self) {
        if let Run::Running {
            choreographer: PartRun::Running(choreographer),
            ..
        } = &self.run
            && self.choreographer.send(ChoreographerInput::Stop).is_err()
        {
            log_ended_before_stop_request(choreographer.name());
        }
    }

    pub fn end(&mut self) -> Option<Result<(), Arc<Error>>> {
        let Run::Running {
            choreographer,
            builder,
        } = &mut self.run
        else {
            return self.ended();
        };
        choreographer.take_end();
        builder.take_end();
        let (PartRun::Ended(choreographer), PartRun::Ended(builder)) = (choreographer, builder)
        else {
            return None;
        };
        let builder = builder.clone().map_err(Error::RunBuilder);
        let choreographer = choreographer.clone().map_err(Error::RunChoreographer);
        self.run = Run::Ended(builder.and(choreographer).map_err(Arc::new));
        self.ended()
    }

    pub fn wake_when_ended(&self, wake: impl Fn() + Clone + Send + 'static) {
        match &self.run {
            Run::Running {
                choreographer,
                builder,
            } => {
                choreographer.wake_when_ended(wake.clone());
                builder.wake_when_ended(wake);
            }
            Run::Ended(_) => wake(),
        }
    }

    #[cfg(unix)]
    pub fn wait_for_stop(&mut self) -> Result<(), Arc<Error>> {
        self.request_stop();
        loop {
            if let Some(ended) = self.end() {
                return ended;
            }
            self.wait_until_ended();
        }
    }

    #[cfg(unix)]
    fn wait_until_ended(&self) {
        if let Run::Running {
            choreographer,
            builder,
        } = &self.run
        {
            choreographer.wait_until_ended();
            builder.wait_until_ended();
        }
    }

    fn ended(&self) -> Option<Result<(), Arc<Error>>> {
        match &self.run {
            Run::Running { .. } => None,
            Run::Ended(ended) => Some(ended.clone()),
        }
    }
}

impl<A: Actor> PartRun<A> {
    fn take_end(&mut self) {
        if let Self::Running(actor) = self
            && let JoinAttempt::Ended(ended) = actor.try_join()
        {
            *self = Self::Ended(ended);
        }
    }

    fn wake_when_ended(&self, wake: impl Fn() + Send + 'static) {
        match self {
            Self::Running(actor) => actor.wake_when_joinable(wake),
            Self::Ended(_) => wake(),
        }
    }

    #[cfg(unix)]
    fn wait_until_ended(&self) {
        if let Self::Running(actor) = self {
            actor.wait_until_joinable();
        }
    }
}

impl StoppableActor for ScenePipeline {
    type Error = Arc<Error>;

    fn request_stop(&mut self) {
        Self::request_stop(self);
    }

    fn try_join(&mut self) -> JoinAttempt<Result<(), Arc<Error>>> {
        self.end().map_or(JoinAttempt::Running, JoinAttempt::Ended)
    }

    fn wake_when_joinable(&self, wake: impl Fn() + Clone + Send + 'static) {
        self.wake_when_ended(wake);
    }

    #[cfg(unix)]
    fn wait_until_joinable(&self) {
        self.wait_until_ended();
    }
}

impl Drop for ScenePipeline {
    fn drop(&mut self) {
        if matches!(self.run, Run::Running { .. }) {
            self.stop_when_dropped();
        }
    }
}

impl SceneSink<'_> {
    #[must_use]
    pub fn any_frame_ended(&self) -> bool {
        self.state.any_frame_ended
    }

    pub fn set_state(&mut self, change: SurfaceChange) -> Result<(), Closed> {
        if self.state.surface.contains(&change) {
            return Ok(());
        }
        self.push(SceneItem::Surface(change.clone()))?;
        self.state.surface.apply(change);
        if self.state.open == OpenFrame::WithoutState {
            self.state.open = OpenFrame::WithState;
        }
        Ok(())
    }

    pub fn end_state_frame(&mut self) -> Result<FrameStatus, Closed> {
        let status = match (self.state.open, self.end) {
            (OpenFrame::WithState, _) | (OpenFrame::WithoutState, Some(_)) => FrameStatus::Ended,
            (OpenFrame::WithoutState, None) | (OpenFrame::AwaitingScene, _) => FrameStatus::Open,
        };
        if status == FrameStatus::Ended {
            (self.choreographer).send(ChoreographerInput::End(self.surface, self.end))?;
            self.state.open = OpenFrame::WithoutState;
        }
        Ok(status)
    }

    fn push(&self, item: SceneItem) -> Result<(), Closed> {
        (self.choreographer).send(ChoreographerInput::change(self.surface, item))
    }
}

impl SinkState {
    fn create_grafted(
        &mut self,
        change: &Change,
        surface: SurfaceId,
        choreographer: &DeliveringSender<ChoreographerInput>,
    ) -> Result<(), Closed> {
        let Some(namespace) =
            (change.grafted_namespace()).filter(|namespace| !self.grafted.contains_key(namespace))
        else {
            return Ok(());
        };
        self.grafted.extend([(namespace, SinkId::default())]);
        let created = SceneItem::Scene(SceneChange::CreateNamespace(namespace));
        choreographer.send(ChoreographerInput::change(surface, created))
    }
}

impl ChangeSink for SceneSink<'_> {
    type Error = Closed;

    fn id(&self) -> SinkId {
        self.state.id.clone()
    }

    fn change(&mut self, change: Change) -> Result<(), Closed> {
        (self.state).create_grafted(&change, self.surface, self.choreographer)?;
        self.push(SceneItem::Scene(SceneChange::Root(change)))
    }

    fn end_frame(&mut self) -> Result<(), Closed> {
        (self.choreographer).send(ChoreographerInput::End(self.surface, self.end))?;
        self.state.any_frame_ended = true;
        self.state.open = OpenFrame::WithoutState;
        Ok(())
    }

    fn restart(&mut self) -> Result<(), Closed> {
        (self.choreographer).send(ChoreographerInput::Restart(self.surface))?;
        self.state.grafted.clear();
        for change in self.state.surface.changes() {
            self.push(SceneItem::Surface(change))?;
        }
        self.state.open = OpenFrame::AwaitingScene;
        Ok(())
    }
}

impl GraftedSink<'_> {
    fn push(&self, change: SceneChange) -> Result<(), Closed> {
        let item = SceneItem::Scene(change);
        (self.choreographer).send(ChoreographerInput::change(self.surface, item))
    }
}

impl ChangeSink for GraftedSink<'_> {
    type Error = Closed;

    fn id(&self) -> SinkId {
        self.id.clone()
    }

    fn change(&mut self, change: Change) -> Result<(), Closed> {
        (self.state).create_grafted(&change, self.surface, self.choreographer)?;
        self.push(SceneChange::Grafted(self.namespace, change))
    }

    fn end_frame(&mut self) -> Result<(), Closed> {
        (self.choreographer).send(ChoreographerInput::End(self.surface, None))
    }

    fn restart(&mut self) -> Result<(), Closed> {
        self.push(SceneChange::ClearNamespace(self.namespace))
    }
}

#[cfg(test)]
mod tests;
