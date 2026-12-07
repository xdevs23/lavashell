// SPDX-License-Identifier: GPL-3.0-only

use crate::attached_messages::handed_buffers;
use crate::fixtures::present_now;
use crate::{
    TestError, connect, count_of, fence_counting, memfd_holding, next_guest_message,
    next_host_message, only_one,
};
use lavashell_hosting_protocol::{GuestRead, SendProgress, SocketWriteError};
use std::os::fd::{AsFd, BorrowedFd};

fn assert_count_refused(
    written: &Result<SendProgress, SocketWriteError>,
    expected_named: usize,
    expected_supplied: usize,
) {
    assert!(
        matches!(
            written,
            Err(SocketWriteError::AttachmentCount { named, supplied })
                if *named == expected_named && *supplied == expected_supplied
        ),
        "{written:?}"
    );
}

#[test]
fn a_guest_writer_refuses_a_missing_or_an_extra_attachment_and_writes_on() -> Result<(), TestError>
{
    let mut connection = connect()?;
    let ready = fence_counting(9)?;
    let extra = fence_counting(1)?;
    assert_count_refused(
        &connection
            .guest_writer
            .write_message(present_now(7, Some(0)), &[]),
        1,
        0,
    );
    assert_count_refused(
        &(connection.guest_writer).write_message(present_now(7, None), &[extra.as_fd()]),
        0,
        1,
    );
    assert_count_refused(
        &(connection.guest_writer)
            .write_message(present_now(7, Some(0)), &[ready.as_fd(), extra.as_fd()]),
        1,
        2,
    );
    let present = present_now(7, Some(0));
    assert_eq!(
        (connection.guest_writer).write_message(present.clone(), &[ready.as_fd()])?,
        SendProgress::AllSent
    );
    let presented = next_guest_message(&mut connection.host_reader)?;
    assert!(matches!(&presented.read, GuestRead::Message(message) if *message == present));
    assert_eq!(count_of(only_one(presented.attachments)?)?, 9);
    Ok(())
}

#[test]
fn a_host_writer_refuses_too_few_or_too_many_buffers_and_writes_on() -> Result<(), TestError> {
    let mut connection = connect()?;
    let memories = [
        memfd_holding(b"a")?,
        memfd_holding(b"b")?,
        memfd_holding(b"c")?,
    ];
    let borrowed: Vec<BorrowedFd<'_>> = memories.iter().map(AsFd::as_fd).collect();
    let answer = handed_buffers(7, [0, 1])?;
    assert_count_refused(
        &connection
            .host_writer
            .write_message(&answer, &borrowed[..1]),
        2,
        1,
    );
    assert_count_refused(
        &connection.host_writer.write_message(&answer, &borrowed),
        2,
        3,
    );
    assert_eq!(
        connection
            .host_writer
            .write_message(&answer, &borrowed[..2])?,
        SendProgress::AllSent
    );
    let handed = next_host_message(&mut connection.guest_reader)?;
    assert_eq!(handed.read, answer);
    assert_eq!(handed.attachments.len(), 2);
    Ok(())
}
