// SPDX-License-Identifier: GPL-3.0-only
use crate::display_frame_requests::NextFrameCallback;
use crate::display_frame_requests::schedule::DisplayFrameSchedule;
use lavashell_core::surface::SurfaceId;
use std::collections::BTreeSet;

const PHONE: SurfaceId = SurfaceId::numbered(1);
const CAR: SurfaceId = SurfaceId::numbered(2);

#[test]
fn a_schedule_without_requests_needs_no_callback() {
    let mut schedule = DisplayFrameSchedule::default();
    assert_eq!(schedule.request([]), NextFrameCallback::Unneeded);
}

#[test]
fn the_first_request_posts_a_callback_and_later_requests_before_the_frame_post_none() {
    let mut schedule = DisplayFrameSchedule::default();
    assert_eq!(schedule.request([PHONE]), NextFrameCallback::Post);
    assert_eq!(schedule.request([PHONE]), NextFrameCallback::AlreadyPosted);
    assert_eq!(schedule.request([CAR]), NextFrameCallback::AlreadyPosted);
    assert_eq!(schedule.request([]), NextFrameCallback::AlreadyPosted);
}

#[test]
fn requests_arriving_together_post_one_callback() {
    let mut schedule = DisplayFrameSchedule::default();
    assert_eq!(
        schedule.request([PHONE, CAR, PHONE]),
        NextFrameCallback::Post
    );
    assert_eq!(schedule.fire([]), BTreeSet::from([PHONE, CAR]));
}

#[test]
fn a_fired_callback_delivers_each_requesting_surface_once_and_leaves_the_schedule_idle() {
    let mut schedule = DisplayFrameSchedule::default();
    let _first_posts = schedule.request([PHONE]);
    let _second_joins = schedule.request([PHONE]);
    assert_eq!(schedule.fire([]), BTreeSet::from([PHONE]));
    assert_eq!(schedule.request([]), NextFrameCallback::Unneeded);
}

#[test]
fn a_request_arriving_as_the_callback_fires_is_delivered_by_that_callback() {
    let mut schedule = DisplayFrameSchedule::default();
    let _posted = schedule.request([PHONE]);
    assert_eq!(schedule.fire([CAR]), BTreeSet::from([PHONE, CAR]));
    assert_eq!(schedule.request([]), NextFrameCallback::Unneeded);
}

#[test]
fn a_request_after_the_callback_fired_posts_the_next_callback() {
    let mut schedule = DisplayFrameSchedule::default();
    let _posted = schedule.request([PHONE]);
    let _delivered = schedule.fire([]);
    assert_eq!(schedule.request([PHONE]), NextFrameCallback::Post);
    assert_eq!(schedule.fire([]), BTreeSet::from([PHONE]));
}

#[test]
fn only_the_surfaces_requesting_the_next_frame_are_delivered_by_it() {
    let mut schedule = DisplayFrameSchedule::default();
    let _both_posted = schedule.request([PHONE, CAR]);
    assert_eq!(schedule.fire([]), BTreeSet::from([PHONE, CAR]));
    assert_eq!(schedule.request([CAR]), NextFrameCallback::Post);
    assert_eq!(schedule.fire([]), BTreeSet::from([CAR]));
    assert_eq!(schedule.request([]), NextFrameCallback::Unneeded);
}

#[test]
fn a_callback_fired_without_a_request_delivers_no_surface() {
    let mut schedule = DisplayFrameSchedule::default();
    assert_eq!(schedule.fire([]), BTreeSet::new());
    assert_eq!(schedule.request([]), NextFrameCallback::Unneeded);
}
