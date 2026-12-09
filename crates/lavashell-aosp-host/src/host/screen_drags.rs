// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
mod drag_source;
mod drop_target;

use super::clip_transfers::{
    ClipReadRefusal, offered_formats, preferred_text_format, start_clip_read,
};
use super::pipes::{AppPipe, DrainedBytes, HostPipes, PipeError};
use super::screens::Screens;
use super::served_capabilities::ServedCapability;
use super::{AospError, AospReports, HostMessage, HostScreen, RunEnded};
use crate::clip::ClipReader;
use crate::drag::{DragControl, DragHandling, DragInput, DragStartId, DragStartOutcome};
use crate::input::ShownSurface;
use crate::native_api::NativeApi;
use drag_source::SourceDrag;
use drop_target::{DropTarget, DroppedOffer, OfferPoint, OfferReports};
use lavashell_core::FlagSet;
use lavashell_core::surface::SurfaceId;
use lavashell_core::transfer::{Cancellation, DragAction, DragActions, TransferId};
use lavashell_ids::IdCounter;
use lavashell_platform::{
    Capability, DragDevice, DragReceiveRefusal, DragRefusal, DragSourceEvent, DragSourceId,
    DragSourceRequest, DragTargetEvent, DragTargetRequest, FormatId, OutputId, PointerDevice,
    TransferWriteEnd,
};
use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, mpsc};

inventory::submit! { ServedCapability(Capability::DragAndDrop) }

const HOST_ACTION: DragAction = DragAction::Copy;

pub(crate) enum DragMessage {
    ControlAttached(Box<dyn DragControl>),
    Input(DragInput, mpsc::SyncSender<DragHandling>),
    Started(DragStartId, DragStartOutcome),
}

pub(crate) enum DragPipesMessage {
    Drained(DragSourceId, DrainedBytes),
    PipesEnded,
}

impl<P: NativeApi> HostScreen<P> {
    pub fn attach_drags(&self, control: impl DragControl + 'static) {
        let attached = DragMessage::ControlAttached(Box::new(control));
        self.post(HostMessage::Drag(self.output(), attached));
    }

    pub fn drag_event(&self, input: DragInput) -> Result<DragHandling, RunEnded> {
        let (reply, answer) = mpsc::sync_channel(1);
        self.post(HostMessage::Drag(
            self.output(),
            DragMessage::Input(input, reply),
        ));
        answer.recv().map_err(|mpsc::RecvError| RunEnded)
    }

    pub fn drag_started(&self, id: DragStartId, outcome: DragStartOutcome) {
        let started = DragMessage::Started(id, outcome);
        self.post(HostMessage::Drag(self.output(), started));
    }
}

struct StartRequest<'request> {
    pointer: PointerDevice,
    surface: SurfaceId,
    formats: &'request [FormatId],
    actions: DragActions,
}

struct StartableDrag {
    output: OutputId,
    format: FormatId,
}

struct ControlledSource {
    control: Box<dyn DragControl>,
    drag: Option<SourceDrag>,
}

#[derive(Default)]
struct ScreenDrags {
    target: DropTarget,
    source: Option<ControlledSource>,
}

struct DroppedClip {
    id: TransferId,
    reader: Box<dyn ClipReader>,
}

pub(super) struct HostDrags {
    screens: BTreeMap<OutputId, ScreenDrags>,
    dropped: Vec<DroppedClip>,
    pipes: HostPipes<DragSourceId>,
    offer_ids: IdCounter,
}

impl HostDrags {
    pub(super) fn new(post: impl Fn(DragPipesMessage) + Send + Sync + 'static) -> Self {
        let post = Arc::new(post);
        let ended = Arc::clone(&post);
        Self {
            screens: BTreeMap::new(),
            dropped: Vec::new(),
            pipes: HostPipes::new(
                move |drag, drained| post(DragPipesMessage::Drained(drag, drained)),
                move || ended(DragPipesMessage::PipesEnded),
            ),
            offer_ids: IdCounter::default(),
        }
    }

    pub(super) fn handle<P: NativeApi>(
        &mut self,
        output: OutputId,
        message: DragMessage,
        shown: Option<ShownSurface>,
        reports: &AospReports<P>,
    ) -> Result<(), AospError> {
        match message {
            DragMessage::ControlAttached(control) => {
                let drags = self.screens.entry(output).or_default();
                match &mut drags.source {
                    Some(source) => source.control = control,
                    detached => {
                        *detached = Some(ControlledSource {
                            control,
                            drag: None,
                        });
                    }
                }
            }
            DragMessage::Input(input, reply) => {
                let handled = self.take_input(output, input, shown, reports)?;
                answer_caller(&reply, handled);
            }
            DragMessage::Started(id, outcome) => {
                let source =
                    (self.screens.get_mut(&output)).and_then(|drags| drags.source.as_mut());
                if let Some(source) = source {
                    source.drag = (source.drag.take()).and_then(|drag| {
                        drag.report_started(id, outcome, drag_device(output), reports)
                    });
                }
            }
        }
        Ok(())
    }

    pub(super) fn handle_pipes<P: NativeApi>(
        &mut self,
        message: DragPipesMessage,
        reports: &AospReports<P>,
    ) -> Result<(), PipeError> {
        match message {
            DragPipesMessage::Drained(drag, drained) => {
                let draining = (self.screens.values_mut())
                    .filter_map(|drags| drags.source.as_mut())
                    .find(|source| (source.drag.as_ref()).is_some_and(|ran| ran.is_draining(drag)));
                if let Some(source) = draining {
                    source.start_drained(drained, reports);
                }
                Ok(())
            }
            DragPipesMessage::PipesEnded => self.pipes.join_ended_worker(),
        }
    }

    pub(super) fn execute_source<P: NativeApi>(
        &mut self,
        request: DragSourceRequest,
        screens: &mut Screens<P>,
        reports: &AospReports<P>,
    ) -> Result<(), AospError> {
        match request {
            DragSourceRequest::Start {
                drag,
                pointer,
                surface,
                formats,
                actions,
            } => {
                let request = StartRequest {
                    pointer,
                    surface,
                    formats: &formats,
                    actions,
                };
                match self.check_start(&request, screens)? {
                    Ok(startable) => self.send_source(drag, startable, reports)?,
                    Err(refusal) => reports.report(DragSourceEvent::Started(drag, Err(refusal))),
                }
            }
            DragSourceRequest::Cancel(drag) => self.stop_source(drag)?,
        }
        Ok(())
    }

    pub(super) fn execute_target<P: NativeApi>(
        &mut self,
        request: DragTargetRequest,
        reports: &AospReports<P>,
    ) -> Result<(), PipeError> {
        match request {
            DragTargetRequest::Answer(id, acceptance) => {
                for drags in self.screens.values_mut() {
                    drags.target.answer(id, acceptance.is_some());
                }
            }
            DragTargetRequest::Receive(id, format) => {
                let started = match self.dropped.iter().find(|clip| clip.id == id) {
                    Some(clip) => start_clip_read(&*clip.reader, &format, &mut self.pipes)?
                        .map_err(receive_refusal),
                    None => Err(DragReceiveRefusal::UnknownOffer),
                };
                reports.report(DragTargetEvent::ReceiveStarted(id, started));
            }
            DragTargetRequest::Finish(id) | DragTargetRequest::Release(id) => {
                self.dropped.retain(|clip| clip.id != id);
            }
        }
        Ok(())
    }

    pub(super) fn forget(&mut self, output: OutputId) -> Result<(), PipeError> {
        let running = (self.screens.remove(&output))
            .and_then(|drags| drags.source)
            .and_then(|source| Some((source.drag?, source.control)));
        match running {
            Some((drag, control)) => drag.stop(&*control, &mut self.pipes),
            None => Ok(()),
        }
    }

    fn take_input<P: NativeApi>(
        &mut self,
        output: OutputId,
        input: DragInput,
        shown: Option<ShownSurface>,
        reports: &AospReports<P>,
    ) -> Result<DragHandling, AospError> {
        let drags = self.screens.entry(output).or_default();
        let target = &mut drags.target;
        let reported = OfferReports {
            offer_ids: &mut self.offer_ids,
            device: drag_device(output),
            reports,
        };
        Ok(match input {
            DragInput::Started(offer) => {
                if let Some(source) = &mut drags.source {
                    source.drag = (source.drag.take()).map(SourceDrag::take_system_drag);
                }
                let formats = offered_formats(offer).into_iter();
                target.offer(formats.map(|format| format.0).collect(), reports)
            }
            DragInput::Entered => target.enter(),
            DragInput::Location(position) => (target)
                .move_to(OfferPoint::on(shown, position), reported)
                .map_err(AospError::NumberDragOffer)?,
            DragInput::Exited => target.leave(reports),
            DragInput::Dropped(position, reader) => {
                let dropped = (target)
                    .drop_at(OfferPoint::on(shown, position), reported)
                    .map_err(AospError::NumberDragOffer)?;
                if let Some(DroppedOffer { id, handling }) = dropped {
                    self.dropped.push(DroppedClip { id, reader });
                    handling
                } else {
                    drop(reader);
                    DragHandling::Unhandled
                }
            }
            DragInput::Ended { dropped } => {
                target.end(reports);
                if let Some(source) = &mut drags.source {
                    source.drag = (source.drag.take()).and_then(|drag| drag.end(dropped, reports));
                }
                DragHandling::Handled
            }
        })
    }

    fn check_start<P: NativeApi>(
        &self,
        request: &StartRequest<'_>,
        screens: &mut Screens<P>,
    ) -> Result<Result<StartableDrag, DragRefusal>, AospError> {
        let Some(screen) = screens.screen_of(request.surface)? else {
            return Ok(Err(DragRefusal::SurfaceClosed));
        };
        if (screen.input_target()).is_none_or(|shown| shown.id != request.surface) {
            return Ok(Err(DragRefusal::SurfaceClosed));
        }
        let output = screen.output();
        if (self.screens.get(&output)).is_none_or(|drags| drags.source.is_none()) {
            return Ok(Err(DragRefusal::Unavailable));
        }
        if !screen.holds(request.pointer) {
            return Ok(Err(DragRefusal::NoPress));
        }
        let Some(format) = preferred_text_format(request.formats) else {
            return Ok(Err(DragRefusal::NoHostFormat));
        };
        if !request.actions.contains(HOST_ACTION) {
            return Ok(Err(DragRefusal::NoHostAction));
        }
        Ok(Ok(StartableDrag { output, format }))
    }

    fn send_source<P: NativeApi>(
        &mut self,
        drag: DragSourceId,
        startable: StartableDrag,
        reports: &AospReports<P>,
    ) -> Result<(), PipeError> {
        let StartableDrag { output, format } = startable;
        let Some(source) = (self.screens.get_mut(&output)).and_then(|drags| drags.source.as_mut())
        else {
            reports.report(DragSourceEvent::Started(
                drag,
                Err(DragRefusal::Unavailable),
            ));
            return Ok(());
        };
        if let Some(superseded) = source.drag.take() {
            let superseded_id = superseded.id();
            superseded.stop(&*source.control, &mut self.pipes)?;
            reports.report(DragSourceEvent::Cancelled(
                superseded_id,
                Cancellation::SourceCancelled,
            ));
        }
        match AppPipe::written_by_app() {
            Ok(AppPipe { app, host }) => {
                self.pipes.drain(drag, host)?;
                source.drag = Some(SourceDrag::draining(drag));
                reports.report(DragSourceEvent::Send {
                    drag,
                    format,
                    pipe: Ok(TransferWriteEnd::from(app)),
                    local: None,
                });
            }
            Err(error) => {
                reports.report(DragSourceEvent::Send {
                    drag,
                    format,
                    pipe: Err(io::Error::from(error)),
                    local: None,
                });
                let refused = Err(DragRefusal::TransferToHostFailed);
                reports.report(DragSourceEvent::Started(drag, refused));
            }
        }
        Ok(())
    }

    fn stop_source(&mut self, drag: DragSourceId) -> Result<(), PipeError> {
        let running = (self.screens.values_mut())
            .filter_map(|drags| drags.source.as_mut())
            .find(|source| (source.drag.as_ref()).is_some_and(|ran| ran.id() == drag));
        match running.and_then(|source| Some((source.drag.take()?, &*source.control))) {
            Some((stopped, control)) => stopped.stop(control, &mut self.pipes),
            None => Ok(()),
        }
    }
}

impl ControlledSource {
    fn start_drained<P: NativeApi>(&mut self, drained: DrainedBytes, reports: &AospReports<P>) {
        self.drag = (self.drag.take())
            .and_then(|drag| drag.start_drained(drained, &*self.control, reports));
    }
}

fn receive_refusal(refusal: ClipReadRefusal) -> DragReceiveRefusal {
    match refusal {
        ClipReadRefusal::NoText | ClipReadRefusal::NoStream => DragReceiveRefusal::NoFormat,
        ClipReadRefusal::Pipe(error) => DragReceiveRefusal::Pipe(error.into()),
    }
}

fn drag_device(output: OutputId) -> DragDevice {
    DragDevice(output.0)
}

fn answer_caller<T>(reply: &mpsc::SyncSender<T>, value: T) {
    if reply.send(value).is_err() {
        log::debug!("the caller that reported a drag event stopped waiting for the answer");
    }
}
