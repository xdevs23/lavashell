// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_hosting_protocol::{
    AttachedInput, AttachedOutput, AttachmentIndex, ColorEncoding, FrameReader, FrameWriter,
    GuestHello, GuestList, HelloReader, ListPull, PresentTiming, Primaries, SocketReadError,
    SurfaceAlpha, SurfaceColor, Transfer,
};
use std::io;
use std::os::unix::net::UnixStream;

#[derive(Debug, thiserror::Error)]
enum SessionTestError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Errno(#[from] rustix::io::Errno),
    #[error(transparent)]
    SendHello(#[from] lavashell_hosting_protocol::SocketSendError),
    #[error(transparent)]
    Handshake(#[from] lavashell_hosting_protocol::HandshakeError),
    #[error(transparent)]
    Read(#[from] SocketReadError),
    #[error(transparent)]
    Detached(#[from] GuestDetached),
    #[error("the host closed the socket before writing the expected message")]
    EndedEarly,
}

fn connected_session() -> Result<(Session, SocketReader<HostToGuest>), SessionTestError> {
    let (host_end, guest_end) = UnixStream::pair()?;
    host_end.set_nonblocking(true)?;
    let mut guest_out = AttachedOutput::new(guest_end.try_clone()?);
    GuestHello::CURRENT.write_to(&mut FrameWriter::new(&mut guest_out))?;
    assert_eq!(guest_out.send()?, SendProgress::AllSent);
    let host_in = AttachedInput::<GuestToHost>::new(host_end.try_clone()?);
    let mut host_out = AttachedOutput::new(host_end);
    let mut host_hello = HelloReader::new(FrameReader::new(host_in));
    let agreed = host_hello
        .read_guest_hello()?
        .answer(&mut FrameWriter::new(&mut host_out))?;
    let sending = host_out.send()?;
    let session = Session::begin(
        SocketReader::new(host_hello.into_frames(), agreed),
        SocketWriter::new(FrameWriter::new(host_out), agreed),
        sending,
        Vec::new(),
    )?;
    let guest_in = AttachedInput::<HostToGuest>::new(guest_end);
    let mut guest_hello = HelloReader::new(FrameReader::new(guest_in));
    let guest_agreed = guest_hello.read_host_answer(GuestHello::CURRENT)?;
    let mut guest_reader = SocketReader::new(guest_hello.into_frames(), guest_agreed);
    let initial = guest_reader.read()?.ok_or(SessionTestError::EndedEarly)?;
    assert_eq!(
        initial.read,
        HostMessage::Pull(ListPull {
            list: GuestList::Scene,
            count: u32::MAX,
        })
    );
    Ok((session, guest_reader))
}

fn rgb_recolor(surface: SurfaceId, primaries: Primaries) -> RecolorSurface {
    RecolorSurface {
        surface,
        color: SurfaceColor {
            primaries,
            transfer: Transfer::Srgb,
            encoding: ColorEncoding::Rgb(SurfaceAlpha::Premultiplied),
        },
    }
}

#[test]
fn pending_fence_supersedes_older_buffer_writes_release_and_delivers_when_ready()
-> Result<(), SessionTestError> {
    let (mut session, mut guest_reader) = connected_session()?;
    let (read_a, write_a) = UnixStream::pair()?;
    let (read_b, write_b) = UnixStream::pair()?;
    let surface = SurfaceId(4);
    let first = Present {
        surface,
        buffer: 0,
        ready: Some(AttachmentIndex(0)),
        timing: PresentTiming::Now,
    };
    assert!(
        session
            .take_present(first, Some(OwnedFd::from(read_a)))?
            .is_empty()
    );
    assert_eq!(session.pending_fences().len(), 1);

    let same_buffer_again = session.take_present(first, None);
    assert!(matches!(
        same_buffer_again,
        Err(GuestDetached::BufferInUse {
            surface: SurfaceId(4),
            buffer: 0,
        })
    ));

    let second = Present {
        surface,
        buffer: 1,
        ready: Some(AttachmentIndex(1)),
        timing: PresentTiming::Now,
    };
    assert!(
        session
            .take_present(second, Some(OwnedFd::from(read_b)))?
            .is_empty()
    );
    assert_eq!(session.pending_fences().len(), 1);
    assert_eq!(session.pending_fences()[0].0, surface);

    let released = guest_reader.read()?.ok_or(SessionTestError::EndedEarly)?;
    assert_eq!(
        released.read,
        HostMessage::Released(Released {
            surface,
            buffer: 0,
            after: Some(AttachmentIndex(0)),
        })
    );
    assert_eq!(released.attachments.len(), 1);

    let mut arrived = Vec::new();
    let flow = session.finish_ready_fences(&[surface], |arrival| {
        arrived.push(arrival);
        Flow::Serving
    });
    assert!(flow == Flow::Serving);
    assert_eq!(arrived.len(), 1);
    assert!(matches!(arrived[0], Arrival::Present(present) if present == second));
    assert!(session.pending_fences().is_empty());

    drop((write_a, write_b));
    Ok(())
}

#[test]
fn recolor_after_fenced_present_waits_for_the_present_before_arriving()
-> Result<(), SessionTestError> {
    let (mut session, guest_reader) = connected_session()?;
    let (fence_read, fence_write) = UnixStream::pair()?;
    let surface = SurfaceId(7);
    let present = Present {
        surface,
        buffer: 0,
        ready: Some(AttachmentIndex(0)),
        timing: PresentTiming::Now,
    };
    let recolor = rgb_recolor(surface, Primaries::DisplayP3);

    assert!(
        session
            .take_message(
                GuestMessage::Present(present),
                vec![OwnedFd::from(fence_read)]
            )?
            .is_empty()
    );
    assert!(
        session
            .take_message(GuestMessage::RecolorSurface(recolor), Vec::new())?
            .is_empty()
    );

    let mut arrived = Vec::new();
    let flow = session.finish_ready_fences(&[surface], |arrival| {
        arrived.push(arrival);
        Flow::Serving
    });
    assert!(flow == Flow::Serving);
    assert_eq!(arrived.len(), 2);
    assert!(matches!(arrived[0], Arrival::Present(seen) if seen == present));
    assert!(matches!(arrived[1], Arrival::RecolorSurface(seen) if seen == recolor));

    drop((fence_write, guest_reader));
    Ok(())
}

#[test]
fn recolor_behind_superseded_fenced_present_precedes_the_superseding_present()
-> Result<(), SessionTestError> {
    let (mut session, mut guest_reader) = connected_session()?;
    let (fence_read, fence_write) = UnixStream::pair()?;
    let surface = SurfaceId(8);
    let first = Present {
        surface,
        buffer: 0,
        ready: Some(AttachmentIndex(0)),
        timing: PresentTiming::Now,
    };
    let recolor = rgb_recolor(surface, Primaries::Rec2020);
    let second = Present {
        surface,
        buffer: 1,
        ready: None,
        timing: PresentTiming::Now,
    };

    assert!(
        session
            .take_message(
                GuestMessage::Present(first),
                vec![OwnedFd::from(fence_read)]
            )?
            .is_empty()
    );
    assert!(
        session
            .take_message(GuestMessage::RecolorSurface(recolor), Vec::new())?
            .is_empty()
    );
    let arrived = session.take_message(GuestMessage::Present(second), Vec::new())?;
    assert_eq!(arrived.len(), 2);
    assert!(matches!(arrived[0], Arrival::RecolorSurface(seen) if seen == recolor));
    assert!(matches!(arrived[1], Arrival::Present(seen) if seen == second));

    let released = guest_reader.read()?.ok_or(SessionTestError::EndedEarly)?;
    assert_eq!(
        released.read,
        HostMessage::Released(Released {
            surface,
            buffer: 0,
            after: Some(AttachmentIndex(0)),
        })
    );
    assert_eq!(released.attachments.len(), 1);

    drop(fence_write);
    Ok(())
}
