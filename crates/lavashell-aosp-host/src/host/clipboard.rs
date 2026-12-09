// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use super::clip_transfers::{
    ClipReadRefusal, SentTextFailure, offered_formats, preferred_text_format, read_sent_text,
    start_clip_read,
};
use super::pipes::{AppPipe, DrainedBytes, HostPipes, PipeError};
use super::served_capabilities::ServedCapability;
use super::{AospHost, AospReports, HostMessage};
use crate::clipboard::{ClipSet, ClipboardAccess};
use crate::native_api::NativeApi;
use lavashell_error_chain::message_chain;
use lavashell_platform::{
    Capability, ClipboardEvent, ClipboardRequest, FormatId, ReceiveRefusal, SelectionId,
    SelectionRefusal, TransferWriteEnd,
};
use std::io;
use std::sync::Arc;

inventory::submit! { ServedCapability(Capability::Clipboard) }

pub(crate) enum ClipboardMessage {
    Attached(Box<dyn ClipboardAccess>),
    Changed,
    Drained(SelectionId, DrainedBytes),
    PipesEnded,
}

impl<P: NativeApi> AospHost<P> {
    pub fn attach_clipboard(&self, access: impl ClipboardAccess + 'static) {
        self.send(HostMessage::Clipboard(ClipboardMessage::Attached(
            Box::new(access),
        )));
    }

    pub fn clipboard_changed(&self) {
        self.send(HostMessage::Clipboard(ClipboardMessage::Changed));
    }
}

pub(crate) struct HostClipboard {
    attached: Option<AttachedClipboard>,
    pipes: HostPipes<SelectionId>,
}

struct AttachedClipboard {
    access: Box<dyn ClipboardAccess>,
    draining: Option<SelectionId>,
}

impl HostClipboard {
    pub(crate) fn new(post: impl Fn(ClipboardMessage) + Send + Sync + 'static) -> Self {
        let post = Arc::new(post);
        let ended = Arc::clone(&post);
        Self {
            attached: None,
            pipes: HostPipes::new(
                move |selection, drained| post(ClipboardMessage::Drained(selection, drained)),
                move || ended(ClipboardMessage::PipesEnded),
            ),
        }
    }

    pub(crate) fn handle<P: NativeApi>(
        &mut self,
        message: ClipboardMessage,
        reports: &AospReports<P>,
    ) -> Result<(), PipeError> {
        match message {
            ClipboardMessage::Attached(access) => {
                let attached = match &mut self.attached {
                    Some(attached) => {
                        attached.access = access;
                        attached
                    }
                    detached => detached.insert(AttachedClipboard {
                        access,
                        draining: None,
                    }),
                };
                report_offer(&*attached.access, reports);
            }
            ClipboardMessage::Changed => {
                if let Some(attached) = &self.attached {
                    report_offer(&*attached.access, reports);
                }
            }
            ClipboardMessage::Drained(selection, drained) => {
                if let Some(attached) = &mut self.attached {
                    attached.finish_drain(selection, drained, reports);
                }
            }
            ClipboardMessage::PipesEnded => return self.pipes.join_ended_worker(),
        }
        Ok(())
    }

    pub(crate) fn execute<P: NativeApi>(
        &mut self,
        request: ClipboardRequest,
        reports: &AospReports<P>,
    ) -> Result<(), PipeError> {
        let Some(attached) = &mut self.attached else {
            refuse_without_clipboard(&request, reports);
            return Ok(());
        };
        match request {
            ClipboardRequest::SetSelection(selection, formats) => {
                attached.start_selection(&mut self.pipes, selection, &formats, reports)
            }
            ClipboardRequest::Receive(receive, format) => {
                let started = start_clip_read(&*attached.access, &format, &mut self.pipes)?;
                let started = started.map_err(receive_refusal);
                reports.report(ClipboardEvent::ReceiveStarted(receive, started));
                Ok(())
            }
        }
    }
}

fn refuse_without_clipboard<P: NativeApi>(request: &ClipboardRequest, reports: &AospReports<P>) {
    match *request {
        ClipboardRequest::SetSelection(selection, ..) => reports.report(
            ClipboardEvent::SelectionSet(selection, Err(SelectionRefusal::Unavailable)),
        ),
        ClipboardRequest::Receive(receive, ..) => reports.report(ClipboardEvent::ReceiveStarted(
            receive,
            Err(ReceiveRefusal::Empty),
        )),
    }
}

fn report_offer<P: NativeApi>(access: &dyn ClipboardAccess, reports: &AospReports<P>) {
    let formats = access.read_offer().map_or_else(Vec::new, offered_formats);
    reports.report(ClipboardEvent::SelectionOffered(formats));
}

fn receive_refusal(refusal: ClipReadRefusal) -> ReceiveRefusal {
    match refusal {
        ClipReadRefusal::NoText => ReceiveRefusal::Empty,
        ClipReadRefusal::NoStream => ReceiveRefusal::NoFormat,
        ClipReadRefusal::Pipe(error) => ReceiveRefusal::Pipe(error.into()),
    }
}

impl AttachedClipboard {
    fn start_selection<P: NativeApi>(
        &mut self,
        pipes: &mut HostPipes<SelectionId>,
        selection: SelectionId,
        formats: &[FormatId],
        reports: &AospReports<P>,
    ) -> Result<(), PipeError> {
        let Some(format) = preferred_text_format(formats) else {
            report_selection_set(selection, Err(SelectionRefusal::NoHostFormat), reports);
            return Ok(());
        };
        match AppPipe::written_by_app() {
            Ok(AppPipe { app, host }) => {
                if let Some(superseded) = self.draining.replace(selection) {
                    pipes.cancel_drain(superseded)?;
                    report_selection_set(superseded, Ok(()), reports);
                }
                pipes.drain(selection, host)?;
                reports.report(ClipboardEvent::SourceSend(
                    selection,
                    format,
                    Ok(TransferWriteEnd::from(app)),
                ));
            }
            Err(error) => {
                let error = io::Error::from(error);
                reports.report(ClipboardEvent::SourceSend(selection, format, Err(error)));
                report_selection_set(
                    selection,
                    Err(SelectionRefusal::TransferToHostFailed),
                    reports,
                );
            }
        }
        Ok(())
    }

    fn finish_drain<P: NativeApi>(
        &mut self,
        selection: SelectionId,
        drained: DrainedBytes,
        reports: &AospReports<P>,
    ) {
        if self
            .draining
            .take_if(|draining| *draining == selection)
            .is_some()
        {
            let outcome = set_drained_text(&*self.access, drained);
            report_selection_set(selection, outcome, reports);
        }
    }
}

fn set_drained_text(
    access: &dyn ClipboardAccess,
    drained: DrainedBytes,
) -> Result<(), SelectionRefusal> {
    let text = read_sent_text(drained).map_err(|failure| {
        let refusal = match failure {
            SentTextFailure::Drain(_) => SelectionRefusal::TransferToHostFailed,
            SentTextFailure::NotUtf8(_) => SelectionRefusal::NoHostFormat,
        };
        log::warn!("{}", message_chain(failure));
        refusal
    })?;
    match access.set_text(&text) {
        ClipSet::Set => Ok(()),
        ClipSet::Refused => Err(SelectionRefusal::HostRefused),
    }
}

fn report_selection_set<P: NativeApi>(
    selection: SelectionId,
    outcome: Result<(), SelectionRefusal>,
    reports: &AospReports<P>,
) {
    reports.report(ClipboardEvent::SelectionSet(selection, outcome));
    if outcome.is_ok() {
        reports.report(ClipboardEvent::SourceCancelled(selection));
    }
}

#[cfg(test)]
mod tests;
