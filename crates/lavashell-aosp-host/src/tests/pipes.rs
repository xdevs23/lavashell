// SPDX-License-Identifier: GPL-3.0-only
use super::TestError;
use crate::host::pipes::{DrainedBytes, HostPipes, Pipe, open_pipe};
use std::fs::File;
use std::io::{self, Read, Write};
use std::sync::{Arc, mpsc};

const DRAINED: u8 = 7;
const CANCELLED: u8 = 8;
const PIPE_CAPACITIES: usize = 4;

fn pipe() -> Result<Pipe, TestError> {
    open_pipe().map_err(TestError::OpenPipe)
}

fn beyond_capacity(pipe: &Pipe) -> Result<Arc<[u8]>, TestError> {
    let capacity = rustix::pipe::fcntl_getpipe_size(&pipe.read).map_err(TestError::PipeCapacity)?;
    Ok((0..=u8::MAX)
        .cycle()
        .take(PIPE_CAPACITIES * capacity)
        .collect())
}

fn draining_pipes() -> (HostPipes<u8>, mpsc::Receiver<(u8, DrainedBytes)>) {
    let (sender, drained) = mpsc::channel();
    let pipes = HostPipes::new(
        move |token, bytes| {
            if sender.send((token, bytes)).is_err() {
                log::warn!("the test stopped reading drained pipes before pipe {token} drained");
            }
        },
        || {},
    );
    (pipes, drained)
}

fn feeding_pipes() -> HostPipes<u8> {
    HostPipes::new(
        |token, bytes| log::warn!("pipe {token} of a feeding test drained: {bytes:?}"),
        || {},
    )
}

fn read_to_end(read: impl Into<File>) -> Result<Vec<u8>, TestError> {
    let mut received = Vec::new();
    let count = (read.into().read_to_end(&mut received)).map_err(TestError::MovePipeBytes)?;
    assert_eq!(count, received.len());
    Ok(received)
}

#[test]
fn feeding_bytes_beyond_the_pipe_capacity_delivers_every_byte() -> Result<(), TestError> {
    let mut pipes = feeding_pipes();
    let fed = pipe()?;
    let bytes = beyond_capacity(&fed)?;
    pipes.feed(fed.write, Arc::clone(&bytes))?;
    assert_eq!(*read_to_end(fed.read)?, *bytes);
    Ok(())
}

#[test]
fn draining_bytes_beyond_the_pipe_capacity_reports_every_byte_at_the_end() -> Result<(), TestError>
{
    let (mut pipes, drained) = draining_pipes();
    let drained_pipe = pipe()?;
    let bytes = beyond_capacity(&drained_pipe)?;
    pipes.drain(DRAINED, drained_pipe.read)?;
    (File::from(drained_pipe.write).write_all(&bytes)).map_err(TestError::MovePipeBytes)?;
    let (token, received) = drained.recv()?;
    assert_eq!((token, &*received?), (DRAINED, &*bytes));
    Ok(())
}

#[test]
fn one_worker_feeds_and_drains_at_once_when_each_waits_for_the_other() -> Result<(), TestError> {
    let (mut pipes, drained) = draining_pipes();
    let fed = pipe()?;
    let drained_pipe = pipe()?;
    let bytes = beyond_capacity(&fed)?;
    pipes.drain(DRAINED, drained_pipe.read)?;
    pipes.feed(fed.write, Arc::clone(&bytes))?;
    let mut relay = File::from(drained_pipe.write);
    let relayed =
        io::copy(&mut File::from(fed.read), &mut relay).map_err(TestError::MovePipeBytes)?;
    drop(relay);
    assert_eq!(usize::try_from(relayed)?, bytes.len());
    let (token, received) = drained.recv()?;
    assert_eq!((token, &*received?), (DRAINED, &*bytes));
    Ok(())
}

#[test]
fn a_feed_whose_reader_left_ends_while_the_worker_keeps_serving() -> Result<(), TestError> {
    let mut pipes = feeding_pipes();
    let abandoned = pipe()?;
    let bytes = beyond_capacity(&abandoned)?;
    drop(abandoned.read);
    pipes.feed(abandoned.write, Arc::clone(&bytes))?;
    let fed = pipe()?;
    pipes.feed(fed.write, Arc::clone(&bytes))?;
    assert_eq!(*read_to_end(fed.read)?, *bytes);
    Ok(())
}

#[test]
fn dropping_the_pipes_joins_the_worker_and_announces_its_end() -> Result<(), TestError> {
    let (ended_sender, ended) = mpsc::channel();
    let mut pipes = HostPipes::<u8>::new(
        |token, bytes| log::warn!("pipe {token} of a feeding test drained: {bytes:?}"),
        move || {
            if ended_sender.send(()).is_err() {
                log::warn!("the test stopped waiting for the end of the pipe transfers");
            }
        },
    );
    let fed = pipe()?;
    pipes.feed(fed.write, Arc::from([1].as_slice()))?;
    drop(pipes);
    assert_eq!(ended.recv(), Ok(()));
    Ok(())
}

#[test]
fn a_drain_whose_writer_closes_early_reports_the_bytes_written_until_then() -> Result<(), TestError>
{
    let (mut pipes, drained) = draining_pipes();
    let drained_pipe = pipe()?;
    pipes.drain(DRAINED, drained_pipe.read)?;
    let mut writer = File::from(drained_pipe.write);
    (writer.write_all(b"part")).map_err(TestError::MovePipeBytes)?;
    drop(writer);
    let (token, received) = drained.recv()?;
    assert_eq!((token, received?), (DRAINED, b"part".to_vec()));
    Ok(())
}

#[test]
fn a_cancelled_drain_closes_its_pipe_and_never_reports() -> Result<(), TestError> {
    let (mut pipes, drained) = draining_pipes();
    let cancelled = pipe()?;
    let bytes = beyond_capacity(&cancelled)?;
    pipes.drain(CANCELLED, cancelled.read)?;
    let mut abandoned = File::from(cancelled.write);
    (abandoned.write_all(b"part")).map_err(TestError::MovePipeBytes)?;
    pipes.cancel_drain(CANCELLED)?;
    let refused = abandoned.write_all(&bytes).map_err(|error| error.kind());
    assert_eq!(refused, Err(io::ErrorKind::BrokenPipe));
    let next = pipe()?;
    pipes.drain(DRAINED, next.read)?;
    drop(next.write);
    let (token, received) = drained.recv()?;
    assert_eq!((token, received?), (DRAINED, Vec::new()));
    drop(pipes);
    assert_eq!(drained.recv().map(|(token, _)| token), Err(mpsc::RecvError));
    Ok(())
}

#[test]
fn dropping_the_pipes_closes_a_drain_whose_writer_stays_open() -> Result<(), TestError> {
    let (mut pipes, drained) = draining_pipes();
    let open = pipe()?;
    let bytes = beyond_capacity(&open)?;
    pipes.drain(DRAINED, open.read)?;
    let mut writer = File::from(open.write);
    (writer.write_all(b"part")).map_err(TestError::MovePipeBytes)?;
    drop(pipes);
    let refused = writer.write_all(&bytes).map_err(|error| error.kind());
    assert_eq!(refused, Err(io::ErrorKind::BrokenPipe));
    assert_eq!(drained.recv().map(|(token, _)| token), Err(mpsc::RecvError));
    Ok(())
}
