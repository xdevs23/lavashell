// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::platform::{COLOR_SCHEME, FONT_ROLES, LOCALES};
use lavashell_core::preferences::{MOTION, MotionPreference};

#[test]
fn a_report_reads_as_the_value_it_holds_and_not_as_a_withdrawal() -> Result<(), FrameFailure> {
    let reduced = read_report(
        &LocalReport::value(&MOTION, MotionPreference::Reduced),
        &MOTION,
    )?;
    assert_eq!(reduced, Reported::Value(MotionPreference::Reduced));
    assert_ne!(reduced, Reported::Withdrawn);
    assert_ne!(reduced, Reported::OtherLocal);
    Ok(())
}

#[test]
fn a_withdrawal_reads_as_withdrawn() -> Result<(), FrameFailure> {
    let withdrawn = read_report(&LocalReport::withdrawn(&COLOR_SCHEME), &COLOR_SCHEME)?;
    assert_eq!(withdrawn, Reported::Withdrawn);
    assert_ne!(withdrawn, Reported::Value(facts().color_scheme));
    Ok(())
}

#[test]
fn a_reported_value_that_matches_the_platform_fact_is_not_a_withdrawal() -> Result<(), FrameFailure>
{
    let scheme = facts().color_scheme;
    let reported = read_report(&LocalReport::value(&COLOR_SCHEME, scheme), &COLOR_SCHEME)?;
    assert_eq!(reported, Reported::Value(scheme));
    assert_ne!(reported, Reported::Withdrawn);
    Ok(())
}

#[test]
fn reported_font_roles_that_match_the_platform_fact_are_not_a_withdrawal()
-> Result<(), FrameFailure> {
    let roles = facts().font_roles;
    let reported = read_report(&LocalReport::value(&FONT_ROLES, roles.clone()), &FONT_ROLES)?;
    assert_eq!(reported, Reported::Value(roles));
    assert_ne!(reported, Reported::Withdrawn);
    Ok(())
}

#[test]
fn a_value_the_local_does_not_count_as_reported_reads_as_withdrawn() -> Result<(), FrameFailure> {
    let empty = read_report(&LocalReport::value(&LOCALES, Vec::new()), &LOCALES)?;
    assert_eq!(empty, Reported::Withdrawn);
    assert_ne!(empty, Reported::Value(Vec::new()));
    Ok(())
}

#[test]
fn a_report_of_another_local_reads_as_other_local() -> Result<(), FrameFailure> {
    let other = read_report(&LocalReport::withdrawn(&MOTION), &COLOR_SCHEME)?;
    assert_eq!(other, Reported::OtherLocal);
    assert_ne!(other, Reported::Withdrawn);
    Ok(())
}

#[test]
fn a_declared_default_reported_as_a_value_cannot_be_told_from_a_withdrawal()
-> Result<(), FrameFailure> {
    let default = MotionPreference::default();
    let reported = read_report(&LocalReport::value(&MOTION, default), &MOTION)?;
    assert_eq!(reported, Reported::Value(default));
    assert_eq!(reported, Reported::Withdrawn);
    Ok(())
}
