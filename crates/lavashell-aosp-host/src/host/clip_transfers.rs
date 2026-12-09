// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use super::pipes::{AppPipe, DrainError, DrainedBytes, HostPipes, PipeError};
use crate::clip::{ClipOffer, ClipReader, ClipText, StreamCopy};
use lavashell_core::transfer::TextFormat;
use lavashell_platform::{FormatId, TransferReadEnd};
use rustix::io::Errno;
use std::string::FromUtf8Error;
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) enum ClipReadRefusal {
    NoText,
    NoStream,
    Pipe(Errno),
}

#[derive(Debug, thiserror::Error)]
pub(super) enum SentTextFailure {
    #[error("cannot read the text that the app sent to the host system")]
    Drain(#[source] DrainError),
    #[error("the app sent text to the host system that is not UTF-8")]
    NotUtf8(#[source] FromUtf8Error),
}

pub(super) fn offered_formats(offer: ClipOffer) -> Vec<FormatId> {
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

pub(super) fn preferred_text_format(formats: &[FormatId]) -> Option<FormatId> {
    TextFormat::by_preference()
        .find(|format| {
            formats
                .iter()
                .any(|offered| offered.0 == format.mime_type())
        })
        .map(|format| FormatId(format.mime_type().to_owned()))
}

pub(super) fn start_clip_read<T: PartialEq + Send + 'static>(
    reader: &dyn ClipReader,
    format: &FormatId,
    pipes: &mut HostPipes<T>,
) -> Result<Result<TransferReadEnd, ClipReadRefusal>, PipeError> {
    if is_text_format(&format.0) {
        start_text_read(reader, pipes)
    } else {
        Ok(start_stream_read(reader, &format.0))
    }
}

pub(super) fn read_sent_text(drained: DrainedBytes) -> Result<String, SentTextFailure> {
    let bytes = drained.map_err(SentTextFailure::Drain)?;
    String::from_utf8(bytes).map_err(SentTextFailure::NotUtf8)
}

fn is_text_format(mime_type: &str) -> bool {
    TextFormat::by_preference().any(|format| format.mime_type() == mime_type)
}

fn start_text_read<T: PartialEq + Send + 'static>(
    reader: &dyn ClipReader,
    pipes: &mut HostPipes<T>,
) -> Result<Result<TransferReadEnd, ClipReadRefusal>, PipeError> {
    let text = match reader.read_text() {
        ClipText::Text(text) => text,
        ClipText::Empty | ClipText::Unreadable => return Ok(Err(ClipReadRefusal::NoText)),
    };
    match AppPipe::read_by_app() {
        Ok(AppPipe { app, host }) => {
            pipes.feed(host, Arc::from(text.into_bytes()))?;
            Ok(Ok(TransferReadEnd::from(app)))
        }
        Err(error) => Ok(Err(ClipReadRefusal::Pipe(error))),
    }
}

fn start_stream_read(
    reader: &dyn ClipReader,
    mime_type: &str,
) -> Result<TransferReadEnd, ClipReadRefusal> {
    let AppPipe { app, host } = AppPipe::read_by_app().map_err(ClipReadRefusal::Pipe)?;
    match reader.copy_stream(mime_type, host) {
        StreamCopy::Started => Ok(TransferReadEnd::from(app)),
        StreamCopy::NoStream => Err(ClipReadRefusal::NoStream),
    }
}
