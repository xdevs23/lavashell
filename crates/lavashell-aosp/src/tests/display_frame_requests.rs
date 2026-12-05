// SPDX-License-Identifier: GPL-3.0-only
use crate::display_frame_requests::{
    DisplayFrameRequests, NextFrameCallback, RequestedDisplayFrames, display_frame_requests,
};
use crate::platform::TestError;
use lavashell_test_fixtures::issued_surface_id;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::collections::BTreeSet;

fn requests() -> Result<(DisplayFrameRequests, RequestedDisplayFrames), TestError> {
    display_frame_requests().map_err(TestError::CreateRequestEvent)
}

#[derive(Debug, PartialEq, Eq)]
enum Reader {
    Woken,
    Asleep,
}

fn reader(requested: &RequestedDisplayFrames) -> Result<Reader, TestError> {
    let wake = requested.wake();
    let mut wake = [PollFd::new(&wake, PollFlags::IN)];
    let at_once = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let ready = poll(&mut wake, Some(&at_once)).map_err(TestError::PollRequestEvent)?;
    Ok(if ready == 0 {
        Reader::Asleep
    } else {
        Reader::Woken
    })
}

fn take_woken(requested: &mut RequestedDisplayFrames) -> Result<NextFrameCallback, TestError> {
    requested.take_woken().map_err(TestError::ReadRequestEvent)
}

#[test]
fn requests_that_never_arrived_leave_the_reader_asleep_without_a_callback() -> Result<(), TestError>
{
    let (_requests, mut requested) = requests()?;
    assert_eq!(reader(&requested)?, Reader::Asleep);
    assert_eq!(take_woken(&mut requested)?, NextFrameCallback::Unneeded);
    assert_eq!(requested.take_due(), BTreeSet::new());
    Ok(())
}

#[test]
fn a_request_wakes_the_reader_once_and_posts_one_callback() -> Result<(), TestError> {
    let phone_surface = issued_surface_id(1)?;
    let (requests, mut requested) = requests()?;
    requests.for_surface(phone_surface).request();
    assert_eq!(reader(&requested)?, Reader::Woken);
    assert_eq!(take_woken(&mut requested)?, NextFrameCallback::Post);
    assert_eq!(reader(&requested)?, Reader::Asleep);
    Ok(())
}

#[test]
fn requests_before_the_reader_wakes_post_one_callback_for_every_requesting_surface()
-> Result<(), TestError> {
    let phone_surface = issued_surface_id(1)?;
    let car_surface = issued_surface_id(2)?;
    let (requests, mut requested) = requests()?;
    let (phone, car) = (
        requests.for_surface(phone_surface),
        requests.for_surface(car_surface),
    );
    phone.request();
    phone.request();
    car.request();
    assert_eq!(take_woken(&mut requested)?, NextFrameCallback::Post);
    assert_eq!(
        take_woken(&mut requested)?,
        NextFrameCallback::AlreadyPosted
    );
    assert_eq!(
        requested.take_due(),
        BTreeSet::from([phone_surface, car_surface])
    );
    assert_eq!(take_woken(&mut requested)?, NextFrameCallback::Unneeded);
    Ok(())
}

#[test]
fn a_request_arriving_while_a_callback_is_posted_is_delivered_by_that_callback()
-> Result<(), TestError> {
    let phone_surface = issued_surface_id(1)?;
    let car_surface = issued_surface_id(2)?;
    let (requests, mut requested) = requests()?;
    requests.for_surface(phone_surface).request();
    assert_eq!(take_woken(&mut requested)?, NextFrameCallback::Post);
    requests.for_surface(car_surface).request();
    assert_eq!(
        requested.take_due(),
        BTreeSet::from([phone_surface, car_surface])
    );
    assert_eq!(take_woken(&mut requested)?, NextFrameCallback::Unneeded);
    Ok(())
}

#[test]
fn a_request_after_the_callback_fired_wakes_the_reader_for_the_next_callback()
-> Result<(), TestError> {
    let phone_surface = issued_surface_id(1)?;
    let (requests, mut requested) = requests()?;
    let phone = requests.for_surface(phone_surface);
    phone.request();
    assert_eq!(take_woken(&mut requested)?, NextFrameCallback::Post);
    assert_eq!(requested.take_due(), BTreeSet::from([phone_surface]));
    assert_eq!(reader(&requested)?, Reader::Asleep);
    phone.request();
    assert_eq!(reader(&requested)?, Reader::Woken);
    assert_eq!(take_woken(&mut requested)?, NextFrameCallback::Post);
    assert_eq!(requested.take_due(), BTreeSet::from([phone_surface]));
    Ok(())
}

#[test]
fn only_the_surfaces_that_requested_the_next_frame_are_delivered_by_it() -> Result<(), TestError> {
    let phone_surface = issued_surface_id(1)?;
    let car_surface = issued_surface_id(2)?;
    let (requests, mut requested) = requests()?;
    let (phone, car) = (
        requests.for_surface(phone_surface),
        requests.for_surface(car_surface),
    );
    phone.request();
    car.request();
    assert_eq!(take_woken(&mut requested)?, NextFrameCallback::Post);
    assert_eq!(
        requested.take_due(),
        BTreeSet::from([phone_surface, car_surface])
    );
    car.request();
    assert_eq!(take_woken(&mut requested)?, NextFrameCallback::Post);
    assert_eq!(requested.take_due(), BTreeSet::from([car_surface]));
    assert_eq!(take_woken(&mut requested)?, NextFrameCallback::Unneeded);
    Ok(())
}

#[test]
fn surfaces_whose_requests_are_all_dropped_post_no_callback() -> Result<(), TestError> {
    let phone_surface = issued_surface_id(1)?;
    let (requests, mut requested) = requests()?;
    let phone = requests.for_surface(phone_surface);
    phone.request();
    assert_eq!(take_woken(&mut requested)?, NextFrameCallback::Post);
    assert_eq!(requested.take_due(), BTreeSet::from([phone_surface]));
    drop((requests, phone));
    assert_eq!(reader(&requested)?, Reader::Asleep);
    assert_eq!(take_woken(&mut requested)?, NextFrameCallback::Unneeded);
    Ok(())
}
