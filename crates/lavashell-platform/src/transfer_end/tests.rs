// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::{PipeProgress, PipeReadBuffer, PipeReadError, PipeWriteBuffer};

#[test]
fn reading_waits_while_the_writer_is_open_and_ends_once_it_closes() -> io::Result<()> {
    let (mut reader, mut writer) = open_transfer_pipe();
    let mut received = [0; 4];
    let waited = reader.read(&mut received).map_err(|error| error.kind());
    assert_eq!(waited, Err(io::ErrorKind::WouldBlock));
    writer.write_all(b"data")?;
    drop(writer);
    assert_eq!(reader.read(&mut received)?, 4);
    assert_eq!(&received, b"data");
    assert_eq!(reader.read(&mut received)?, 0);
    Ok(())
}

#[test]
fn writing_fails_once_the_reader_is_gone() {
    let (reader, mut writer) = open_transfer_pipe();
    drop(reader);
    let refused = writer.write(b"data").map_err(|error| error.kind());
    assert_eq!(refused, Err(io::ErrorKind::BrokenPipe));
}

#[test]
fn pipe_buffers_carry_binary_data_through_the_pipe() -> Result<(), PipeReadError> {
    let expected: Vec<u8> = (0..=u8::MAX).cycle().take(5000).collect();
    let (mut reader, mut writer) = open_transfer_pipe();
    let mut received = PipeReadBuffer::default();
    assert_eq!(received.read_from(&mut reader)?, PipeProgress::Pending);
    let mut sent = PipeWriteBuffer::new(Arc::from(expected.as_slice()));
    let written = sent.write_to(&mut writer).map_err(PipeReadError::Read)?;
    assert_eq!(written, PipeProgress::Complete);
    assert_eq!(received.read_from(&mut reader)?, PipeProgress::Pending);
    drop(writer);
    assert_eq!(received.read_from(&mut reader)?, PipeProgress::Complete);
    assert_eq!(received.into_bytes(), expected);
    Ok(())
}

#[derive(Clone, Default)]
struct Wakes(Arc<Mutex<u32>>);

impl Wakes {
    fn waker(&self) -> impl FnOnce() + Send + 'static {
        let wakes = self.clone();
        move || *lock_wakes(&wakes.0) += 1
    }

    fn count(&self) -> u32 {
        *lock_wakes(&self.0)
    }
}

fn lock_wakes(wakes: &Mutex<u32>) -> MutexGuard<'_, u32> {
    wakes.lock().unwrap_or_else(PoisonError::into_inner)
}

#[test]
fn a_watched_reader_wakes_once_bytes_arrive_and_again_once_the_writer_closes() -> io::Result<()> {
    let (mut reader, mut writer) = open_transfer_pipe();
    let watched = reader.watch_source()?;
    let wakes = Wakes::default();
    watched.wake_when_ready(wakes.waker());
    assert_eq!(wakes.count(), 0);
    writer.write_all(b"first")?;
    assert_eq!(wakes.count(), 1);
    let mut received = PipeReadBuffer::default();
    assert_eq!(
        received.read_from(&mut reader).map_err(io::Error::other)?,
        PipeProgress::Pending
    );
    watched.wake_when_ready(wakes.waker());
    writer.write_all(b" second")?;
    assert_eq!(wakes.count(), 2);
    watched.wake_when_ready(wakes.waker());
    assert_eq!(wakes.count(), 3);
    assert_eq!(
        received.read_from(&mut reader).map_err(io::Error::other)?,
        PipeProgress::Pending
    );
    watched.wake_when_ready(wakes.waker());
    drop(writer);
    assert_eq!(wakes.count(), 4);
    assert_eq!(
        received.read_from(&mut reader).map_err(io::Error::other)?,
        PipeProgress::Complete
    );
    assert_eq!(received.into_bytes(), b"first second");
    Ok(())
}

#[test]
fn a_dropped_watch_never_wakes() -> io::Result<()> {
    let (reader, mut writer) = open_transfer_pipe();
    let watched = reader.watch_source()?;
    let wakes = Wakes::default();
    watched.wake_when_ready(wakes.waker());
    drop(watched);
    writer.write_all(b"data")?;
    drop(writer);
    assert_eq!(wakes.count(), 0);
    Ok(())
}

#[test]
fn a_watched_writer_is_ready_at_once() -> io::Result<()> {
    let (reader, writer) = open_transfer_pipe();
    let wakes = Wakes::default();
    writer.watch_source()?.wake_when_ready(wakes.waker());
    assert_eq!(wakes.count(), 1);
    drop(reader);
    Ok(())
}
