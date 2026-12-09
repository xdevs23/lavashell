// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::{TestError, TestResult};
use lavashell_platform::{Readiness, WatchEvent, WatchRequest};
use lavashell_test_fixtures::issued_surface_id;
use std::io::{self, Read, Write};

#[derive(Debug, thiserror::Error)]
enum CallerError {
    #[error(transparent)]
    Transfer(#[from] Error),
    #[error("the transfer was cancelled")]
    Cancelled(#[from] Cancellation),
}

#[test]
fn a_transfer_started_after_the_watches_closed_is_cancelled() -> TestResult {
    let watches = Watches::default();
    watches.close();
    let pipes = PipeTransfers::new(&watches);
    let outcome = Rc::new(RefCell::new(None));
    let reported = Rc::clone(&outcome);
    let done: ReadCompletion<CallerError> =
        Box::new(move |result| *reported.borrow_mut() = Some(result));
    let (reader, writer) = io::pipe()?;
    let transfer = Transfer::receive(reader.into(), issued_surface_id(1)?, plain_text(), done);
    assert!(pipes.start(transfer).is_none());
    assert!(matches!(
        *outcome.borrow(),
        Some(Err(CallerError::Cancelled(Cancellation::AppClosed)))
    ));
    drop(writer);
    Ok(())
}

type Outcome<T> = Rc<RefCell<Option<Result<T, CallerError>>>>;

type Completion<T> = Box<dyn FnOnce(Result<T, CallerError>)>;

fn recording<T: 'static>() -> (Outcome<T>, Completion<T>) {
    let outcome = Rc::new(RefCell::new(None));
    let reported = Rc::clone(&outcome);
    (
        outcome,
        Box::new(move |result| *reported.borrow_mut() = Some(result)),
    )
}

fn watched(watches: &Watches) -> Vec<(WatchId, Readiness)> {
    (watches.take_requests().into_iter())
        .filter_map(|request| match request {
            WatchRequest::Watch(id, _, readiness) => Some((id, readiness)),
            WatchRequest::Resume(_) | WatchRequest::Unwatch(_) => None,
        })
        .collect()
}

fn ready(watches: &Watches, watch: WatchId) -> Vec<WatchRequest> {
    watches.handle(WatchEvent::Ready(watch));
    watches.take_requests()
}

fn plain_text() -> FormatId {
    FormatId("text/plain".to_owned())
}

#[test]
fn bytes_sent_into_a_writable_pipe_reach_the_reader_once_the_pipe_is_ready() -> TestResult {
    let watches = Watches::default();
    let pipes = PipeTransfers::new(&watches);
    let (mut reader, writer) = io::pipe()?;
    let (outcome, done) = recording();
    let watch = pipes
        .start(Transfer::send(writer.into(), Arc::from(&b"data"[..]), done))
        .ok_or(TestError::Missing("the watch of the transfer"))?;
    assert_eq!(watched(&watches), [(watch, Readiness::Writable)]);
    assert!(outcome.borrow().is_none());
    assert!(matches!(
        ready(&watches, watch).as_slice(),
        [WatchRequest::Unwatch(unwatched)] if *unwatched == watch
    ));
    assert!(matches!(*outcome.borrow(), Some(Ok(()))));
    let mut received = Vec::new();
    assert_eq!(reader.read_to_end(&mut received)?, 4);
    assert_eq!(received, b"data");
    Ok(())
}

#[test]
fn a_receive_keeps_its_watch_while_the_writer_sends_chunks_and_ends_once_the_writer_closes()
-> TestResult {
    let watches = Watches::default();
    let pipes = PipeTransfers::new(&watches);
    let (reader, mut writer) = io::pipe()?;
    let (outcome, done) = recording();
    let surface = issued_surface_id(1)?;
    let watch = pipes
        .start(Transfer::receive(
            reader.into(),
            surface,
            plain_text(),
            done,
        ))
        .ok_or(TestError::Missing("the watch of the transfer"))?;
    assert_eq!(watched(&watches), [(watch, Readiness::Readable)]);
    for chunk in [&b"first"[..], b" second"] {
        writer.write_all(chunk)?;
        assert!(matches!(
            ready(&watches, watch).as_slice(),
            [WatchRequest::Resume(resumed)] if *resumed == watch
        ));
        assert!(outcome.borrow().is_none());
    }
    drop(writer);
    assert!(matches!(
        ready(&watches, watch).as_slice(),
        [WatchRequest::Unwatch(unwatched)] if *unwatched == watch
    ));
    let Some(Ok(received)) = outcome.borrow_mut().take() else {
        return Err(TestError::Missing("the received data"));
    };
    assert_eq!(received.mime_type, "text/plain");
    assert_eq!(received.bytes, b"first second");
    Ok(())
}

#[test]
fn a_cancelled_receive_ends_with_the_reason_closes_its_pipe_and_ignores_later_readiness()
-> TestResult {
    let watches = Watches::default();
    let pipes = PipeTransfers::new(&watches);
    let (reader, mut writer) = io::pipe()?;
    let (outcome, done) = recording::<ReceivedData>();
    let watch = pipes
        .start(Transfer::receive(
            reader.into(),
            issued_surface_id(1)?,
            plain_text(),
            done,
        ))
        .ok_or(TestError::Missing("the watch of the transfer"))?;
    assert_eq!(watched(&watches), [(watch, Readiness::Readable)]);
    pipes.cancel([watch], Cancellation::SurfaceClosed);
    assert!(matches!(
        watches.take_requests().as_slice(),
        [WatchRequest::Unwatch(unwatched)] if *unwatched == watch
    ));
    assert!(matches!(
        *outcome.borrow(),
        Some(Err(CallerError::Cancelled(Cancellation::SurfaceClosed)))
    ));
    let refused = writer.write(b"late").map_err(|error| error.kind());
    assert_eq!(refused, Err(io::ErrorKind::BrokenPipe));
    assert!(ready(&watches, watch).is_empty());
    Ok(())
}

#[test]
fn a_send_into_a_pipe_without_a_reader_ends_with_the_write_failure() -> TestResult {
    let watches = Watches::default();
    let pipes = PipeTransfers::new(&watches);
    let (reader, writer) = io::pipe()?;
    drop(reader);
    let (outcome, done) = recording();
    let watch = pipes
        .start(Transfer::send(writer.into(), Arc::from(&b"data"[..]), done))
        .ok_or(TestError::Missing("the watch of the transfer"))?;
    assert_eq!(watched(&watches), [(watch, Readiness::Writable)]);
    assert!(matches!(
        ready(&watches, watch).as_slice(),
        [WatchRequest::Unwatch(unwatched)] if *unwatched == watch
    ));
    assert!(matches!(
        *outcome.borrow(),
        Some(Err(CallerError::Transfer(Error::WritePipe(_))))
    ));
    Ok(())
}

#[test]
fn closing_the_transfers_ends_every_open_transfer_and_releases_its_watch() -> TestResult {
    let watches = Watches::default();
    let pipes = PipeTransfers::new(&watches);
    let (reader, writer) = io::pipe()?;
    let (outcome, done) = recording::<ReceivedData>();
    let watch = pipes
        .start(Transfer::receive(
            reader.into(),
            issued_surface_id(1)?,
            plain_text(),
            done,
        ))
        .ok_or(TestError::Missing("the watch of the transfer"))?;
    assert_eq!(watched(&watches), [(watch, Readiness::Readable)]);
    pipes.close();
    assert!(matches!(
        watches.take_requests().as_slice(),
        [WatchRequest::Unwatch(unwatched)] if *unwatched == watch
    ));
    assert!(matches!(
        *outcome.borrow(),
        Some(Err(CallerError::Cancelled(Cancellation::AppClosed)))
    ));
    drop(writer);
    Ok(())
}
