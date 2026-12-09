// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use super::pipes::{AppPipe, DrainError, DrainedBytes, HostPipes, PipeError};
use super::served_capabilities::ServedCapability;
use super::{AospHost, AospReports, HostMessage};
use crate::clip::{ClipOffer, ClipText, StreamCopy};
use crate::clipboard::{ClipSet, ClipboardAccess};
use crate::native_api::NativeApi;
use lavashell_core::transfer::TextFormat;
use lavashell_error_chain::message_chain;
use lavashell_platform::{
    Capability, ClipboardEvent, ClipboardRequest, FormatId, ReceiveRefusal, SelectionId,
    SelectionRefusal, TransferReadEnd, TransferWriteEnd,
};
use std::io;
use std::string::FromUtf8Error;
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
                let started = if is_text_format(&format.0) {
                    start_text_receive(&*attached.access, &mut self.pipes)?
                } else {
                    start_stream_receive(&*attached.access, &format.0)
                };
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

fn offered_formats(offer: ClipOffer) -> Vec<FormatId> {
    let ClipOffer { text, stream_types } = offer;
    let text_types = (text.then(TextFormat::by_preference).into_iter().flatten())
        .map(|format| format.mime_type().to_owned());
    let mut formats: Vec<FormatId> = Vec::new();
    for mime_type in text_types.chain(stream_types) {
        if !formats.iter().any(|offered| offered.0 == mime_type) {
            formats.push(FormatId(mime_type));
        }
    }
    formats
}

fn is_text_format(mime_type: &str) -> bool {
    TextFormat::by_preference().any(|format| format.mime_type() == mime_type)
}

impl AttachedClipboard {
    fn start_selection<P: NativeApi>(
        &mut self,
        pipes: &mut HostPipes<SelectionId>,
        selection: SelectionId,
        formats: &[FormatId],
        reports: &AospReports<P>,
    ) -> Result<(), PipeError> {
        let preferred = TextFormat::by_preference().find(|format| {
            formats
                .iter()
                .any(|offered| offered.0 == format.mime_type())
        });
        let Some(format) = preferred else {
            report_selection_set(selection, Err(SelectionRefusal::NoHostFormat), reports);
            return Ok(());
        };
        let format = FormatId(format.mime_type().to_owned());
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
    let bytes = drained.map_err(|error| {
        log::warn!("{}", message_chain(SelectionFailure::Drain(error)));
        SelectionRefusal::TransferToHostFailed
    })?;
    let text = String::from_utf8(bytes).map_err(|error| {
        log::warn!("{}", message_chain(SelectionFailure::NotUtf8(error)));
        SelectionRefusal::NoHostFormat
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

fn start_text_receive(
    access: &dyn ClipboardAccess,
    pipes: &mut HostPipes<SelectionId>,
) -> Result<Result<TransferReadEnd, ReceiveRefusal>, PipeError> {
    let text = match access.read_text() {
        ClipText::Text(text) => text,
        ClipText::Empty | ClipText::Unreadable => return Ok(Err(ReceiveRefusal::Empty)),
    };
    match AppPipe::read_by_app() {
        Ok(AppPipe { app, host }) => {
            pipes.feed(host, Arc::from(text.into_bytes()))?;
            Ok(Ok(TransferReadEnd::from(app)))
        }
        Err(error) => Ok(Err(ReceiveRefusal::Pipe(error.into()))),
    }
}

fn start_stream_receive(
    access: &dyn ClipboardAccess,
    mime_type: &str,
) -> Result<TransferReadEnd, ReceiveRefusal> {
    let AppPipe { app, host } =
        AppPipe::read_by_app().map_err(|error| ReceiveRefusal::Pipe(error.into()))?;
    match access.copy_stream(mime_type, host) {
        StreamCopy::Started => Ok(TransferReadEnd::from(app)),
        StreamCopy::NoStream => Err(ReceiveRefusal::NoFormat),
    }
}

#[derive(Debug, thiserror::Error)]
enum SelectionFailure {
    #[error("cannot read the selection that the app sent for the clipboard")]
    Drain(#[source] DrainError),
    #[error("the app sent clipboard text that is not UTF-8")]
    NotUtf8(#[source] FromUtf8Error),
}

#[cfg(test)]
mod tests;
