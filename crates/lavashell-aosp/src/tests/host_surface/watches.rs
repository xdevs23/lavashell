// SPDX-License-Identifier: GPL-3.0-only
use super::{Host, Sent, display, displayed};
use crate::platform::TestError;
use lavashell_core::prelude::Density;
use lavashell_platform::{Readiness, WatchEvent, WatchId, WatchRequest};
use std::os::fd::OwnedFd;

const FIRST: WatchId = WatchId(1);

const SECOND: WatchId = WatchId(2);

struct Pipe {
    reader: OwnedFd,
    writer: OwnedFd,
}

fn pipe() -> Result<Pipe, TestError> {
    let (reader, writer) = rustix::pipe::pipe().map_err(TestError::CreatePipe)?;
    Ok(Pipe { reader, writer })
}

fn watch_writable(host: &mut Host, id: WatchId) -> Result<OwnedFd, TestError> {
    let Pipe { reader, writer } = pipe()?;
    host.watch(WatchRequest::Watch(id, writer, Readiness::Writable))?;
    Ok(reader)
}

fn ready(id: WatchId) -> [Sent; 1] {
    [Sent::Watch(WatchEvent::Ready(id))]
}

#[test]
fn the_host_reports_a_readable_watch_once_data_arrives() -> Result<(), TestError> {
    let mut host = displayed(display(Density::ONE))?;
    let Pipe { reader, writer } = pipe()?;
    host.watch(WatchRequest::Watch(FIRST, reader, Readiness::Readable))?;
    let _second_reader = watch_writable(&mut host, SECOND)?;
    assert_eq!(host.next_sent()?, ready(SECOND));
    let _written = rustix::io::write(&writer, &[1]).map_err(TestError::WritePipe)?;
    assert_eq!(host.next_sent()?, ready(FIRST));
    Ok(())
}

#[test]
fn the_host_reports_a_ready_watch_once_until_the_view_resumes_it() -> Result<(), TestError> {
    let mut host = displayed(display(Density::ONE))?;
    let _first_reader = watch_writable(&mut host, FIRST)?;
    assert_eq!(host.next_sent()?, ready(FIRST));
    let _second_reader = watch_writable(&mut host, SECOND)?;
    assert_eq!(host.next_sent()?, ready(SECOND));
    host.watch(WatchRequest::Resume(FIRST))?;
    assert_eq!(host.next_sent()?, ready(FIRST));
    Ok(())
}

#[test]
fn the_host_reports_no_ended_watch_after_a_resume() -> Result<(), TestError> {
    let mut host = displayed(display(Density::ONE))?;
    let _first_reader = watch_writable(&mut host, FIRST)?;
    assert_eq!(host.next_sent()?, ready(FIRST));
    host.watch(WatchRequest::Unwatch(FIRST))?;
    host.watch(WatchRequest::Resume(FIRST))?;
    let _second_reader = watch_writable(&mut host, SECOND)?;
    assert_eq!(host.next_sent()?, ready(SECOND));
    Ok(())
}
