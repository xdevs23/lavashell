// SPDX-License-Identifier: GPL-3.0-only
use super::{ClipboardMessage, HostClipboard};
use crate::host::pipes::DrainError;
use crate::tests::TestError;
use crate::tests::clipboard::{
    Reported, SimulatedClipboard, clipboard_reports, sent_pipe, text_formats,
};
use lavashell_actor::{Receiver, mailbox};
use lavashell_platform::{
    ClipboardEvent, ClipboardRequest, PipeReadError, SelectionId, SelectionRefusal,
};
use std::io;
use std::os::fd::OwnedFd;
use std::sync::mpsc;

const OLDER: SelectionId = SelectionId(1);
const NEWER: SelectionId = SelectionId(2);

fn clipboard_events(reported: &Receiver<Reported>) -> Result<Vec<ClipboardEvent>, TestError> {
    Ok((reported.take_arrived()?.into_iter())
        .filter_map(|reported| match reported {
            Reported::Clipboard(event) => Some(event),
            Reported::Other => None,
        })
        .collect())
}

fn only_sent_pipe(
    events: Vec<ClipboardEvent>,
    selection: SelectionId,
) -> Result<OwnedFd, TestError> {
    let [sent] = <[ClipboardEvent; 1]>::try_from(events).map_err(TestError::Unexpected)?;
    sent_pipe(sent, selection)
}

fn posting_clipboard() -> (HostClipboard, mpsc::Receiver<ClipboardMessage>) {
    let (posted, worker_messages) = mpsc::channel();
    let clipboard = HostClipboard::new(move |message| {
        if posted.send(message).is_err() {
            log::debug!("the test stopped reading the messages of the pipe transfers");
        }
    });
    (clipboard, worker_messages)
}

fn assert_only_the_end_of_the_pipe_transfers_was_posted(posted: &mpsc::Receiver<ClipboardMessage>) {
    let messages: Vec<_> = posted.iter().collect();
    assert!(matches!(
        messages.as_slice(),
        [ClipboardMessage::PipesEnded]
    ));
}

#[test]
fn a_drain_that_fails_refuses_the_selection_as_not_carried_to_the_host() -> Result<(), TestError> {
    let access = SimulatedClipboard::new();
    let set_texts = access.clone();
    let (sender, reported) = mailbox();
    let reports = clipboard_reports(&sender);
    let (mut clipboard, posted) = posting_clipboard();
    clipboard.handle(ClipboardMessage::Attached(Box::new(access)), &reports)?;
    let selection = ClipboardRequest::SetSelection(OLDER, text_formats());
    clipboard.execute(selection, &reports)?;
    let mut events = clipboard_events(&reported)?;
    let pipe = only_sent_pipe(events.split_off(1), OLDER)?;
    let failure = PipeReadError::Read(io::ErrorKind::InvalidData.into());
    let drained = ClipboardMessage::Drained(OLDER, Err(DrainError::Read(failure)));
    clipboard.handle(drained, &reports)?;
    let refused = clipboard_events(&reported)?;
    assert!(
        matches!(
            refused.as_slice(),
            [ClipboardEvent::SelectionSet(
                OLDER,
                Err(SelectionRefusal::TransferToHostFailed)
            )]
        ),
        "{refused:?}"
    );
    drop(clipboard);
    drop(pipe);
    assert_only_the_end_of_the_pipe_transfers_was_posted(&posted);
    assert_eq!(set_texts.set_texts(), Vec::<String>::new());
    Ok(())
}

#[test]
fn an_older_selection_drained_after_a_newer_one_started_never_reaches_the_clipboard()
-> Result<(), TestError> {
    let access = SimulatedClipboard::new();
    let set_texts = access.clone();
    let (sender, reported) = mailbox();
    let reports = clipboard_reports(&sender);
    let (mut clipboard, posted) = posting_clipboard();
    clipboard.handle(ClipboardMessage::Attached(Box::new(access)), &reports)?;
    clipboard.execute(
        ClipboardRequest::SetSelection(OLDER, text_formats()),
        &reports,
    )?;
    let mut offered_and_sent = clipboard_events(&reported)?;
    let older = only_sent_pipe(offered_and_sent.split_off(1), OLDER)?;
    clipboard.execute(
        ClipboardRequest::SetSelection(NEWER, text_formats()),
        &reports,
    )?;
    let mut superseded = clipboard_events(&reported)?;
    let newer = only_sent_pipe(superseded.split_off(2), NEWER)?;
    assert!(
        matches!(
            superseded.as_slice(),
            [
                ClipboardEvent::SelectionSet(OLDER, Ok(())),
                ClipboardEvent::SourceCancelled(OLDER)
            ]
        ),
        "{superseded:?}"
    );
    let stale = ClipboardMessage::Drained(OLDER, Ok(b"older".to_vec()));
    clipboard.handle(stale, &reports)?;
    assert!(clipboard_events(&reported)?.is_empty());
    clipboard.handle(
        ClipboardMessage::Drained(NEWER, Ok(b"newer".to_vec())),
        &reports,
    )?;
    let set = clipboard_events(&reported)?;
    assert!(
        matches!(
            set.as_slice(),
            [
                ClipboardEvent::SelectionSet(NEWER, Ok(())),
                ClipboardEvent::SourceCancelled(NEWER)
            ]
        ),
        "{set:?}"
    );
    drop(clipboard);
    drop((older, newer));
    assert_only_the_end_of_the_pipe_transfers_was_posted(&posted);
    assert_eq!(set_texts.set_texts(), ["newer"]);
    Ok(())
}
