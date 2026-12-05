// SPDX-License-Identifier: GPL-3.0-only
use crate::display_frame_requests::NextFrameCallback;
use crate::display_frame_requests::schedule::DisplayFrameSchedule;
use crate::platform::TestError;
use lavashell_test_fixtures::issued_surface_id;
use std::collections::BTreeSet;

#[test]
fn a_schedule_without_requests_needs_no_callback() {
    let mut schedule = DisplayFrameSchedule::default();
    assert_eq!(schedule.request([]), NextFrameCallback::Unneeded);
}

#[test]
fn the_first_request_posts_a_callback_and_later_requests_before_the_frame_post_none()
-> Result<(), TestError> {
    let phone = issued_surface_id(1)?;
    let car = issued_surface_id(2)?;
    let mut schedule = DisplayFrameSchedule::default();
    assert_eq!(schedule.request([phone]), NextFrameCallback::Post);
    assert_eq!(schedule.request([phone]), NextFrameCallback::AlreadyPosted);
    assert_eq!(schedule.request([car]), NextFrameCallback::AlreadyPosted);
    assert_eq!(schedule.request([]), NextFrameCallback::AlreadyPosted);
    Ok(())
}

#[test]
fn requests_arriving_together_post_one_callback() -> Result<(), TestError> {
    let phone = issued_surface_id(1)?;
    let car = issued_surface_id(2)?;
    let mut schedule = DisplayFrameSchedule::default();
    assert_eq!(
        schedule.request([phone, car, phone]),
        NextFrameCallback::Post
    );
    assert_eq!(schedule.fire([]), BTreeSet::from([phone, car]));
    Ok(())
}

#[test]
fn a_fired_callback_delivers_each_requesting_surface_once_and_leaves_the_schedule_idle()
-> Result<(), TestError> {
    let phone = issued_surface_id(1)?;
    let mut schedule = DisplayFrameSchedule::default();
    let _first_posts = schedule.request([phone]);
    let _second_joins = schedule.request([phone]);
    assert_eq!(schedule.fire([]), BTreeSet::from([phone]));
    assert_eq!(schedule.request([]), NextFrameCallback::Unneeded);
    Ok(())
}

#[test]
fn a_request_arriving_as_the_callback_fires_is_delivered_by_that_callback() -> Result<(), TestError>
{
    let phone = issued_surface_id(1)?;
    let car = issued_surface_id(2)?;
    let mut schedule = DisplayFrameSchedule::default();
    let _posted = schedule.request([phone]);
    assert_eq!(schedule.fire([car]), BTreeSet::from([phone, car]));
    assert_eq!(schedule.request([]), NextFrameCallback::Unneeded);
    Ok(())
}

#[test]
fn a_request_after_the_callback_fired_posts_the_next_callback() -> Result<(), TestError> {
    let phone = issued_surface_id(1)?;
    let mut schedule = DisplayFrameSchedule::default();
    let _posted = schedule.request([phone]);
    let _delivered = schedule.fire([]);
    assert_eq!(schedule.request([phone]), NextFrameCallback::Post);
    assert_eq!(schedule.fire([]), BTreeSet::from([phone]));
    Ok(())
}

#[test]
fn only_the_surfaces_requesting_the_next_frame_are_delivered_by_it() -> Result<(), TestError> {
    let phone = issued_surface_id(1)?;
    let car = issued_surface_id(2)?;
    let mut schedule = DisplayFrameSchedule::default();
    let _both_posted = schedule.request([phone, car]);
    assert_eq!(schedule.fire([]), BTreeSet::from([phone, car]));
    assert_eq!(schedule.request([car]), NextFrameCallback::Post);
    assert_eq!(schedule.fire([]), BTreeSet::from([car]));
    assert_eq!(schedule.request([]), NextFrameCallback::Unneeded);
    Ok(())
}

#[test]
fn a_callback_fired_without_a_request_delivers_no_surface() {
    let mut schedule = DisplayFrameSchedule::default();
    assert_eq!(schedule.fire([]), BTreeSet::new());
    assert_eq!(schedule.request([]), NextFrameCallback::Unneeded);
}
