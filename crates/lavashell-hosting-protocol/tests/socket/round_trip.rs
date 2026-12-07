// SPDX-License-Identifier: GPL-3.0-only

use crate::attached_messages::{handed_buffers, released};
use crate::fixtures::{
    facts_in, pointer_move, present_now, pull, request_surface, viewport_of_width,
};
use crate::{
    TestError, connect, contents_of, count_of, fence_counting, host_message_bytes, identity_of,
    long_text, memfd_holding, next_guest_message, next_host_message, only_one, send_raw,
};
use lavashell_core::platform::ColorScheme;
use lavashell_hosting_protocol::{
    GuestList, GuestMessage, GuestRead, ListFlow, ListRead, SceneElement, SceneHead, SceneRevision,
    SendProgress, UpdateBase,
};
use std::io::{Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::{iter, slice};

#[test]
fn a_memfd_an_eventfd_and_a_pipe_reach_the_peer_with_their_messages() -> Result<(), TestError> {
    let mut connection = connect()?;
    let request = request_surface(7);
    assert_eq!(
        connection
            .guest_writer
            .write_message(request.clone(), &[])?,
        SendProgress::AllSent
    );
    let requested = next_guest_message(&mut connection.host_reader)?;
    assert!(matches!(&requested.read, GuestRead::Message(message) if *message == request));
    assert!(requested.attachments.is_empty());

    let pixels = b"pixels of buffer 0";
    let memory = memfd_holding(pixels)?;
    let answer = handed_buffers(7, [0])?;
    assert_eq!(
        connection
            .host_writer
            .write_message(&answer, &[memory.as_fd()])?,
        SendProgress::AllSent
    );
    let handed = next_host_message(&mut connection.guest_reader)?;
    assert_eq!(handed.read, answer);
    assert_eq!(
        contents_of(only_one(handed.attachments)?, pixels.len())?,
        pixels
    );

    let ready = fence_counting(3)?;
    let present = present_now(7, Some(0));
    assert_eq!(
        (connection.guest_writer).write_message(present.clone(), &[ready.as_fd()])?,
        SendProgress::AllSent
    );
    let presented = next_guest_message(&mut connection.host_reader)?;
    assert!(matches!(&presented.read, GuestRead::Message(message) if *message == present));
    assert_eq!(count_of(only_one(presented.attachments)?)?, 3);

    let (pipe_reader, mut pipe_writer) = std::io::pipe()?;
    let release = released(7, Some(1));
    assert_eq!(
        (connection.host_writer).write_message(&release, &[pipe_reader.as_fd()])?,
        SendProgress::AllSent
    );
    drop(pipe_reader);
    pipe_writer.write_all(b"released")?;
    drop(pipe_writer);
    let releasing = next_host_message(&mut connection.guest_reader)?;
    assert_eq!(releasing.read, release);
    let mut after = Vec::new();
    let read = std::fs::File::from(only_one(releasing.attachments)?).read_to_end(&mut after)?;
    assert_eq!(read, b"released".len());
    assert_eq!(after, b"released");
    Ok(())
}

#[test]
fn handed_buffers_arrive_in_the_order_of_their_attachment_indexes() -> Result<(), TestError> {
    let mut connection = connect()?;
    let contents: Vec<Vec<u8>> = (0..4)
        .map(|index| format!("buffer {index}").into_bytes())
        .collect();
    let memories = (contents.iter())
        .map(|contents| memfd_holding(contents))
        .collect::<Result<Vec<_>, _>>()?;
    let borrowed: Vec<BorrowedFd<'_>> = memories.iter().map(AsFd::as_fd).collect();
    let answer = handed_buffers(7, 0..4)?;
    assert_eq!(
        connection.host_writer.write_message(&answer, &borrowed)?,
        SendProgress::AllSent
    );
    let handed = next_host_message(&mut connection.guest_reader)?;
    assert_eq!(handed.read, answer);
    assert_eq!(handed.attachments.len(), contents.len());
    for (memory, contents) in handed.attachments.into_iter().zip(&contents) {
        assert_eq!(&contents_of(memory, contents.len())?, contents);
    }
    Ok(())
}

#[test]
fn more_buffers_than_one_send_carries_cross_in_one_message() -> Result<(), TestError> {
    let mut connection = connect()?;
    let memory = memfd_holding(b"shared")?;
    let most_buffers = u64::from(u8::MAX);
    let answer = handed_buffers(7, 0..most_buffers)?;
    let borrowed = vec![memory.as_fd(); usize::from(u8::MAX)];
    assert_eq!(
        connection.host_writer.write_message(&answer, &borrowed)?,
        SendProgress::AllSent
    );
    let release = released(7, Some(most_buffers));
    let fence = fence_counting(1)?;
    assert_eq!(
        connection
            .host_writer
            .write_message(&release, &[fence.as_fd()])?,
        SendProgress::AllSent
    );
    let handed = next_host_message(&mut connection.guest_reader)?;
    assert_eq!(handed.read, answer);
    assert_eq!(handed.attachments.len(), borrowed.len());
    let shared = identity_of(&memory)?;
    for received in &handed.attachments {
        assert_eq!(identity_of(received)?, shared);
    }
    let releasing = next_host_message(&mut connection.guest_reader)?;
    assert_eq!(releasing.read, release);
    assert_eq!(count_of(only_one(releasing.attachments)?)?, 1);
    Ok(())
}

#[test]
fn messages_and_list_frames_without_attachments_interleave_with_attached_ones()
-> Result<(), TestError> {
    let mut connection = connect()?;
    let memory = memfd_holding(b"buffer")?;
    let release_fence = fence_counting(2)?;
    let host_sends = [
        (viewport_of_width(360.0)?, None),
        (facts_in(ColorScheme::Dark), None),
        (handed_buffers(7, [0])?, Some(memory.as_fd())),
        (pointer_move(1, 20.0), None),
        (pull(GuestList::Scene, 4), None),
        (released(7, Some(1)), Some(release_fence.as_fd())),
    ];
    for (message, attachment) in &host_sends {
        let attachments: Vec<BorrowedFd<'_>> = attachment.iter().copied().collect();
        assert_eq!(
            connection
                .host_writer
                .write_message(message, &attachments)?,
            SendProgress::AllSent
        );
    }
    for (message, attachment) in &host_sends {
        let received = next_host_message(&mut connection.guest_reader)?;
        assert_eq!(&received.read, message);
        assert_eq!(
            received.attachments.len(),
            usize::from(attachment.is_some())
        );
    }

    let head = SceneHead {
        revision: SceneRevision(1),
        base: UpdateBase::Empty,
    };
    let mut scene = ListFlow::<SceneHead, iter::Empty<SceneElement>>::scene();
    scene.pull(4);
    scene.replace(head, iter::empty())?;
    assert_eq!(
        connection.guest_writer.write_list(&mut scene)?,
        SendProgress::AllSent
    );
    let ready = fence_counting(5)?;
    assert_eq!(
        (connection.guest_writer).write_message(present_now(7, Some(0)), &[ready.as_fd()])?,
        SendProgress::AllSent
    );
    let opened = next_guest_message(&mut connection.host_reader)?;
    assert!(matches!(&opened.read, GuestRead::Scene(ListRead::Opened(opened)) if *opened == head));
    let ended = next_guest_message(&mut connection.host_reader)?;
    assert!(matches!(ended.read, GuestRead::Scene(ListRead::BatchEnded)));
    let finished = next_guest_message(&mut connection.host_reader)?;
    assert!(matches!(
        finished.read,
        GuestRead::Scene(ListRead::Finished(SceneRevision(1)))
    ));
    for list_frame in [opened, ended, finished] {
        assert!(list_frame.attachments.is_empty());
    }
    let presented = next_guest_message(&mut connection.host_reader)?;
    assert!(matches!(
        &presented.read,
        GuestRead::Message(GuestMessage::Present(present)) if present.ready.is_some()
    ));
    assert_eq!(count_of(only_one(presented.attachments)?)?, 5);
    Ok(())
}

#[test]
fn an_attachment_received_together_with_an_earlier_frame_stays_with_its_own_frame()
-> Result<(), TestError> {
    let mut connection = connect()?;
    let text = long_text(0);
    assert_eq!(
        connection.host_writer.write_message(&text, &[])?,
        SendProgress::AllSent
    );
    assert_eq!(next_host_message(&mut connection.guest_reader)?.read, text);
    let unattached = released(7, None);
    let attached = released(7, Some(0));
    let fence = fence_counting(4)?;
    let agreed = connection.agreed;
    let unattached_bytes = host_message_bytes(agreed, slice::from_ref(&unattached))?;
    send_raw(&connection.host_socket, &unattached_bytes, &[])?;
    let attached_bytes = host_message_bytes(agreed, slice::from_ref(&attached))?;
    send_raw(&connection.host_socket, &attached_bytes, &[fence.as_fd()])?;
    let first = next_host_message(&mut connection.guest_reader)?;
    assert_eq!(first.read, unattached);
    assert!(first.attachments.is_empty());
    let second = next_host_message(&mut connection.guest_reader)?;
    assert_eq!(second.read, attached);
    assert_eq!(count_of(only_one(second.attachments)?)?, 4);
    Ok(())
}
