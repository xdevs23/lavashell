// SPDX-License-Identifier: GPL-3.0-only
use crate::TestResult;
use crate::shown::{ActivationTint, GRAFT_SIZE, GUEST_BOX, quit_color};
use lavashell_core::geometry::Axis;
use lavashell_core::keyboard::{Key, Shortcut};
use lavashell_core::reactive::State;
use lavashell_core::ui::{Modifier, Ui};
use lavashell_core::view::InputAnswer;
use lavashell_core::view::View;
use lavashell_hosting::serve_hosted_view;
use lavashell_hosting_protocol::{
    AttachedInput, AttachedOutput, FrameReader, FrameWriter, GuestHello, GuestMessage, GuestToHost,
    HelloReader, HostMessage, HostToGuest, InputSequence, InputVerdict, SendProgress, SocketReader,
    SocketWriter, SurfaceId,
};
use lavashell_test_fixtures::NoText;
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;

pub const QUIT: Shortcut = Shortcut::control(Key::Character('q'));
const UNKNOWN_FRAME_KIND: u8 = u8::MAX;

pub fn compose_guest() -> impl FnMut(&mut Ui) + 'static {
    let activations = State::new(0_u32);
    let quit_seen = State::new(false);
    move |ui| {
        let seeing = quit_seen.clone();
        let root = Modifier::new()
            .size(GRAFT_SIZE.width, GRAFT_SIZE.height)
            .on_key(move |shortcut| {
                if shortcut == QUIT {
                    seeing.set(true);
                }
                false
            });
        let (counting, count, seen) = (activations.clone(), activations.get(), quit_seen.get());
        ui.layout(Axis::Horizontal, root, move |ui| {
            let activated = Modifier::new()
                .background(ActivationTint::after(count).color())
                .focusable(true)
                .on_activate(move |_| counting.update(|count| *count = count.saturating_add(1)));
            ui.spacer(GUEST_BOX.width, GUEST_BOX.height, activated);
            let quit = Modifier::new().background(quit_color(seen));
            ui.spacer(GUEST_BOX.width, GUEST_BOX.height, quit);
        });
    }
}

pub(crate) fn socket_from_stdin() -> io::Result<UnixStream> {
    Ok(UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?))
}

pub fn serve_guest() -> TestResult {
    let view = View::new(lavashell_test_fixtures::facts(), compose_guest());
    Ok(serve_hosted_view(socket_from_stdin()?, view, NoText)?)
}

fn read_until_host_closes(mut socket: UnixStream) -> TestResult {
    match socket.read_to_end(&mut Vec::new()) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::ConnectionReset => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn say_hello(output: &mut AttachedOutput) -> TestResult {
    GuestHello::CURRENT.write_to(&mut FrameWriter::new(&mut *output))?;
    assert_eq!(output.send()?, SendProgress::AllSent);
    Ok(())
}

pub fn send_garbage_after_hello() -> TestResult {
    let mut socket = socket_from_stdin()?;
    say_hello(&mut AttachedOutput::new(socket.try_clone()?))?;
    socket.write_all(&[UNKNOWN_FRAME_KIND; 8])?;
    read_until_host_closes(socket)
}

pub fn send_garbage_instead_of_hello() -> TestResult {
    let mut socket = socket_from_stdin()?;
    socket.write_all(&[UNKNOWN_FRAME_KIND; 8])?;
    read_until_host_closes(socket)
}

fn send_after_handshake(message: GuestMessage) -> TestResult {
    let socket = socket_from_stdin()?;
    let mut output = AttachedOutput::new(socket.try_clone()?);
    say_hello(&mut output)?;
    let input = AttachedInput::<HostToGuest>::new(socket.try_clone()?);
    let agreed = HelloReader::new(FrameReader::new(input)).read_host_answer(GuestHello::CURRENT)?;
    let mut writer = SocketWriter::<GuestToHost>::new(FrameWriter::new(output), agreed);
    assert_eq!(writer.write_message(message, &[])?, SendProgress::AllSent);
    read_until_host_closes(socket)
}

pub fn settle_unsent_input() -> TestResult {
    send_after_handshake(GuestMessage::InputVerdict(InputVerdict {
        sequence: InputSequence(u64::MAX),
        outcome: InputAnswer::Unhandled,
    }))
}

pub fn destroy_unknown_surface() -> TestResult {
    send_after_handshake(GuestMessage::DestroySurface(SurfaceId(0)))
}

pub fn settle_input_twice() -> TestResult {
    let socket = socket_from_stdin()?;
    let mut output = AttachedOutput::new(socket.try_clone()?);
    say_hello(&mut output)?;
    let input = AttachedInput::<HostToGuest>::new(socket.try_clone()?);
    let mut hello = HelloReader::new(FrameReader::new(input));
    let agreed = hello.read_host_answer(GuestHello::CURRENT)?;
    let mut reader = SocketReader::<HostToGuest>::new(hello.into_frames(), agreed);
    let mut writer = SocketWriter::<GuestToHost>::new(FrameWriter::new(output), agreed);
    let sequence = loop {
        let Some(attached) = reader.read()? else {
            return Ok(());
        };
        if let HostMessage::Input(forwarded) = attached.read {
            break forwarded.sequence;
        }
    };
    let verdict = GuestMessage::InputVerdict(InputVerdict {
        sequence,
        outcome: InputAnswer::Handled,
    });
    assert_eq!(
        writer.write_message(verdict.clone(), &[])?,
        SendProgress::AllSent
    );
    assert_eq!(writer.write_message(verdict, &[])?, SendProgress::AllSent);
    read_until_host_closes(socket)
}
