// SPDX-License-Identifier: GPL-3.0-only
use crate::locals_reader::LocalsReader;
use crate::surface_records::SurfaceRecords;
use crate::surface_records::test_error::SurfaceRecordsTestError;
use crate::test_error::TestResult;
use crate::test_host::closed_hosted_views;
use crate::view_actor::ViewError;
use lavashell_core::geometry::Size;
use lavashell_core::local::{Local, LocalReport};
use lavashell_core::platform::{
    COLOR_SCHEME, ColorScheme, GestureThresholds, KEY_REPEAT, LAYOUT_DIRECTION, LONG_PRESS,
    LayoutDirection, SLOP, report_gestures,
};
use lavashell_core::preferences::{
    CONTRAST, ContrastPreference, MOTION, MotionPreference, PreferenceOverrides,
    REDUCED_TRANSPARENCY, TEXT_SCALING, TextScaling,
};
use lavashell_core::surface::SurfaceId;
use lavashell_core::ui::Ui;
use lavashell_core::units::{Density, DpExt, SpExt};
use lavashell_platform::SurfaceEvent;
use lavashell_test_fixtures::facts;
use std::cell::Cell;
use std::time::Duration;

struct Opened<T> {
    surface: SurfaceId,
    reader: LocalsReader<T>,
}

fn open<T: Clone + 'static>(
    records: &mut SurfaceRecords,
    read: impl Fn(&Ui) -> T + 'static,
) -> Result<Opened<T>, ViewError> {
    let (view, reader) = LocalsReader::view(facts(), read);
    records.provide_locals(&view);
    let size = Size::new(100.dp(), 50.dp());
    let surface = records.open(view, size, Density::ONE, None)?;
    Ok(Opened { surface, reader })
}

fn read<T: Clone + 'static>(records: &mut SurfaceRecords, opened: &Opened<T>) -> TestResult<T> {
    let view = (records.view_mut(opened.surface)).ok_or(SurfaceRecordsTestError::NotOpen)?;
    opened.reader.read(view)
}

fn report(records: &mut SurfaceRecords, reports: impl IntoIterator<Item = LocalReport>) {
    for report in reports {
        records.report_local(report);
    }
    records.provide_reported_locals();
}

fn motion_and_contrast(ui: &Ui) -> (MotionPreference, ContrastPreference) {
    (ui.local(&MOTION), ui.local(&CONTRAST))
}

fn overriding_motion() -> PreferenceOverrides {
    PreferenceOverrides {
        motion: Some(MotionPreference::Full),
        ..PreferenceOverrides::default()
    }
}

#[test]
fn a_new_view_reads_the_overrides_in_place_of_the_reports_of_the_host() -> TestResult {
    let overrides = PreferenceOverrides {
        text_scaling: TextScaling::linear(1.5),
        motion: Some(MotionPreference::Full),
        reduced_transparency: Some(true),
        contrast: Some(ContrastPreference::More),
    };
    let mut records = SurfaceRecords::new(&overrides, closed_hosted_views());
    report(
        &mut records,
        [
            LocalReport::value(&MOTION, MotionPreference::Reduced),
            LocalReport::value(&CONTRAST, ContrastPreference::NoPreference),
            LocalReport::value(&REDUCED_TRANSPARENCY, false),
        ],
    );
    let opened = open(&mut records, |ui| {
        (
            ui.local(&TEXT_SCALING).to_dp(12.sp()),
            motion_and_contrast(ui),
            ui.local(&REDUCED_TRANSPARENCY),
        )
    })?;
    let expected = (
        18.dp(),
        (MotionPreference::Full, ContrastPreference::More),
        true,
    );
    assert_eq!(read(&mut records, &opened)?, expected);
    Ok(())
}

#[test]
fn an_override_wins_over_a_report_of_its_local_in_every_open_view() -> TestResult {
    let mut records = SurfaceRecords::new(&overriding_motion(), closed_hosted_views());
    let views = [
        open(&mut records, motion_and_contrast)?,
        open(&mut records, motion_and_contrast)?,
    ];
    report(
        &mut records,
        [
            LocalReport::value(&MOTION, MotionPreference::Reduced),
            LocalReport::value(&CONTRAST, ContrastPreference::More),
        ],
    );
    for opened in &views {
        let expected = (MotionPreference::Full, ContrastPreference::More);
        assert_eq!(read(&mut records, opened)?, expected);
    }
    Ok(())
}

#[test]
fn a_withdrawal_by_the_host_leaves_an_override_in_place() -> TestResult {
    let overrides = PreferenceOverrides {
        motion: Some(MotionPreference::Reduced),
        ..PreferenceOverrides::default()
    };
    let mut records = SurfaceRecords::new(&overrides, closed_hosted_views());
    let opened = open(&mut records, |ui| ui.local(&MOTION))?;
    report(&mut records, [LocalReport::withdrawn(&MOTION)]);
    assert_eq!(read(&mut records, &opened)?, MotionPreference::Reduced);
    Ok(())
}

#[test]
fn a_later_report_of_a_local_replaces_the_earlier_one_and_a_withdrawal_counts_as_one() -> TestResult
{
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
    let opened = open(&mut records, |ui| ui.local(&COLOR_SCHEME))?;
    report(
        &mut records,
        [
            LocalReport::value(&COLOR_SCHEME, ColorScheme::Dark),
            LocalReport::value(&COLOR_SCHEME, ColorScheme::Light),
        ],
    );
    assert_eq!(read(&mut records, &opened)?, ColorScheme::Light);
    report(
        &mut records,
        [LocalReport::value(&COLOR_SCHEME, ColorScheme::Dark)],
    );
    assert_eq!(read(&mut records, &opened)?, ColorScheme::Dark);
    report(
        &mut records,
        [
            LocalReport::value(&COLOR_SCHEME, ColorScheme::Light),
            LocalReport::withdrawn(&COLOR_SCHEME),
        ],
    );
    assert_eq!(read(&mut records, &opened)?, facts().color_scheme);
    Ok(())
}

#[test]
fn a_view_opened_after_a_report_reads_the_reported_value() -> TestResult {
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
    let gestures = GestureThresholds {
        slop: 6.dp(),
        long_press: Duration::from_millis(400),
        double_press: Duration::from_millis(250),
    };
    report(
        &mut records,
        report_gestures(gestures)
            .into_iter()
            .chain([LocalReport::value(
                &LAYOUT_DIRECTION,
                LayoutDirection::RightToLeft,
            )]),
    );
    let opened = open(&mut records, |ui| {
        (
            ui.local(&LAYOUT_DIRECTION),
            ui.local(&SLOP),
            ui.local(&LONG_PRESS),
        )
    })?;
    let expected = (
        LayoutDirection::RightToLeft,
        Some(gestures.slop),
        gestures.long_press,
    );
    assert_eq!(read(&mut records, &opened)?, expected);
    Ok(())
}

thread_local! {
    static MOTION_FOLLOWED: Cell<u32> = const { Cell::new(0) };
    static CONTRAST_FOLLOWED: Cell<u32> = const { Cell::new(0) };
}

static FOLLOWS_MOTION: Local<MotionPreference> = Local::following(|locals| {
    MOTION_FOLLOWED.set(MOTION_FOLLOWED.get() + 1);
    locals.get(&MOTION)
});

static FOLLOWS_CONTRAST: Local<ContrastPreference> = Local::following(|locals| {
    CONTRAST_FOLLOWED.set(CONTRAST_FOLLOWED.get() + 1);
    locals.get(&CONTRAST)
});

fn followed() -> (u32, u32) {
    (MOTION_FOLLOWED.get(), CONTRAST_FOLLOWED.get())
}

#[test]
fn a_derived_value_reruns_once_per_batch_that_reports_its_local_unless_it_is_overridden()
-> TestResult {
    let mut records = SurfaceRecords::new(&overriding_motion(), closed_hosted_views());
    let opened = open(&mut records, |ui| {
        (ui.local(&FOLLOWS_MOTION), ui.local(&FOLLOWS_CONTRAST))
    })?;
    let first = (MotionPreference::Full, ContrastPreference::NoPreference);
    assert_eq!(read(&mut records, &opened)?, first);
    let (motion, contrast) = followed();
    report(
        &mut records,
        [
            LocalReport::value(&MOTION, MotionPreference::Reduced),
            LocalReport::value(&CONTRAST, ContrastPreference::More),
        ],
    );
    assert_eq!(followed(), (motion, contrast + 1));
    report(
        &mut records,
        [
            LocalReport::value(&CONTRAST, ContrastPreference::NoPreference),
            LocalReport::value(&CONTRAST, ContrastPreference::More),
            LocalReport::value(&CONTRAST, ContrastPreference::NoPreference),
        ],
    );
    assert_eq!(followed(), (motion, contrast + 2));
    report(&mut records, []);
    assert_eq!(followed(), (motion, contrast + 2));
    assert_eq!(read(&mut records, &opened)?, first);
    Ok(())
}

#[test]
fn a_reported_motion_leaves_the_contrast_as_it_was() -> TestResult {
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
    let opened = open(&mut records, motion_and_contrast)?;
    report(
        &mut records,
        [LocalReport::value(&CONTRAST, ContrastPreference::More)],
    );
    report(
        &mut records,
        [LocalReport::value(&MOTION, MotionPreference::Reduced)],
    );
    let expected = (MotionPreference::Reduced, ContrastPreference::More);
    assert_eq!(read(&mut records, &opened)?, expected);
    Ok(())
}

#[test]
fn reports_reach_the_open_views_once_provided() -> TestResult {
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
    let opened = open(&mut records, |ui| ui.local(&LAYOUT_DIRECTION))?;
    records.report_local(LocalReport::value(
        &LAYOUT_DIRECTION,
        LayoutDirection::RightToLeft,
    ));
    assert_eq!(read(&mut records, &opened)?, facts().layout_direction);
    records.provide_reported_locals();
    assert_eq!(read(&mut records, &opened)?, LayoutDirection::RightToLeft);
    Ok(())
}

#[test]
fn a_closed_surface_gets_no_reports() -> TestResult {
    let mut records = SurfaceRecords::new(&PreferenceOverrides::default(), closed_hosted_views());
    let opened = open(&mut records, |ui| ui.local(&KEY_REPEAT))?;
    assert!(
        records
            .handle(opened.surface, &SurfaceEvent::Closed)
            .is_some()
    );
    report(&mut records, [LocalReport::value(&KEY_REPEAT, None)]);
    assert_eq!(read(&mut records, &opened)?, facts().key_repeat);
    Ok(())
}
