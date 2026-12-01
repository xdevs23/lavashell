// SPDX-License-Identifier: GPL-3.0-only
use super::{SeatDevice, SeatSet};
use crate::native::device::{keyboard_device, protocol_id};
use crate::native::wire_messages::FakeCompositor;
use crate::sctk;
use crate::test_error::TestError;
use lavashell_platform::{
    InputPress, InputSerial, KeyPress, KeyboardDevice, PointerDevice, PointerPress,
};
use sctk::reexports::client::delegate_noop;
use sctk::reexports::client::protocol::{wl_keyboard, wl_registry, wl_seat};

const SERIAL: InputSerial = InputSerial(52);

struct Client;

delegate_noop!(Client: ignore wl_registry::WlRegistry);

delegate_noop!(Client: ignore wl_seat::WlSeat);

delegate_noop!(Client: ignore wl_keyboard::WlKeyboard);

fn key_press(keyboard: KeyboardDevice) -> InputPress {
    InputPress::Key(KeyPress {
        keyboard,
        serial: SERIAL,
    })
}

#[test]
fn a_key_press_belongs_to_the_seat_of_its_keyboard_and_to_no_seat_once_the_keyboard_is_gone()
-> Result<(), TestError> {
    let compositor = FakeCompositor::new()?;
    let qh = compositor.connection.new_event_queue::<Client>().handle();
    let registry = compositor.connection.display().get_registry(&qh, ());
    let seats = [1, 2].map(|name| registry.bind::<wl_seat::WlSeat, _, _>(name, 7, &qh, ()));
    let keyboards = seats.each_ref().map(|seat| seat.get_keyboard(&qh, ()));
    let mut seat_set = SeatSet::new(seats.iter().cloned());
    for (seat, keyboard) in seats.iter().zip(&keyboards) {
        seat_set.attach(seat, SeatDevice::Keyboard(keyboard.clone()));
    }
    let second = key_press(keyboard_device(&keyboards[1]));
    assert_eq!(seat_set.press_seat(second), Some(&seats[1]));
    assert_eq!(
        seat_set.press_seat(key_press(KeyboardDevice(u64::MAX))),
        None
    );
    let _removal_is_not_needed = seat_set.detach_keyboard(&seats[1]);
    assert_eq!(seat_set.press_seat(second), None);
    Ok(())
}

#[test]
fn a_pointer_press_does_not_belong_to_the_seat_of_a_keyboard_with_the_same_protocol_id()
-> Result<(), TestError> {
    let compositor = FakeCompositor::new()?;
    let qh = compositor.connection.new_event_queue::<Client>().handle();
    let registry = compositor.connection.display().get_registry(&qh, ());
    let seat = registry.bind::<wl_seat::WlSeat, _, _>(1, 7, &qh, ());
    let keyboard = seat.get_keyboard(&qh, ());
    let pointer = PointerDevice(protocol_id(&keyboard));
    let mut seat_set = SeatSet::new([seat.clone()].into_iter());
    seat_set.attach(&seat, SeatDevice::Keyboard(keyboard));
    let press = InputPress::Pointer(PointerPress {
        pointer,
        serial: SERIAL,
    });
    assert_eq!(seat_set.press_seat(press), None);
    Ok(())
}
