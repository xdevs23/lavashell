// SPDX-License-Identifier: GPL-3.0-only
use crate::{FrameFailure, NoText, WithoutFailures, facts, system_palettes};
use icu_locale_core::langid;
use lavashell_core::geometry::{Size, Viewport};
use lavashell_core::local::{HostLocal, LocalReport};
use lavashell_core::platform::{
    AnimationSpeed, ColorScheme, FontRole, FontRoles, KeyRepeat, LayoutDirection, PlatformFacts,
    RoleFont,
};
use lavashell_core::scene::SceneBuilder;
use lavashell_core::units::{Density, Dp, DpExt};
use lavashell_core::view::{View, frame_into};
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::time::Duration;

const WINDOW: Viewport = Viewport::new(Size::new(Dp::new(100.0), Dp::new(100.0)), Density::ONE);

#[derive(Clone, Debug, PartialEq)]
pub enum Reported<T> {
    Value(T),
    Withdrawn,
    OtherLocal,
}

#[derive(Debug)]
pub struct ReportReading<T> {
    readings: Option<Readings<T>>,
}

#[derive(Debug)]
struct Readings<T> {
    after_report: Vec<Option<T>>,
    after_withdrawal: Vec<Option<T>>,
}

pub fn read_report<T: Clone + PartialEq + fmt::Debug + Send + 'static>(
    report: &LocalReport,
    local: &'static HostLocal<T>,
) -> Result<ReportReading<T>, FrameFailure> {
    let withdrawal = LocalReport::withdrawn(local);
    if report.key() != withdrawal.key() {
        return Ok(ReportReading { readings: None });
    }
    Ok(ReportReading {
        readings: Some(Readings {
            after_report: read_on_each_platform(report, local)?,
            after_withdrawal: read_on_each_platform(&withdrawal, local)?,
        }),
    })
}

impl<T: PartialEq> PartialEq<Reported<T>> for ReportReading<T> {
    fn eq(&self, expected: &Reported<T>) -> bool {
        match (&self.readings, expected) {
            (None, Reported::OtherLocal) => true,
            (Some(readings), Reported::Withdrawn) => {
                readings.after_report == readings.after_withdrawal
            }
            (Some(readings), Reported::Value(value)) => {
                (readings.after_report.iter()).all(|read| read.as_ref() == Some(value))
            }
            (None, Reported::Value(_) | Reported::Withdrawn) | (Some(_), Reported::OtherLocal) => {
                false
            }
        }
    }
}

fn read_on_each_platform<T: Clone + PartialEq + 'static>(
    report: &LocalReport,
    local: &'static HostLocal<T>,
) -> Result<Vec<Option<T>>, FrameFailure> {
    [facts(), facts_with_other_platform_values()]
        .into_iter()
        .map(|platform| read_after(report, local, platform))
        .collect()
}

fn read_after<T: Clone + PartialEq + 'static>(
    report: &LocalReport,
    local: &'static HostLocal<T>,
    platform: PlatformFacts,
) -> Result<Option<T>, FrameFailure> {
    let read = Rc::new(RefCell::new(None));
    let record = Rc::clone(&read);
    let mut view = View::new(platform, move |ui| {
        let _earlier_read_of_the_frame = record.borrow_mut().replace(ui.local(local));
    });
    report.provide_to(&view);
    frame_into(&mut view, WINDOW, &mut NoText, &mut SceneBuilder::default()).without_failures()?;
    Ok(read.take())
}

fn facts_with_other_platform_values() -> PlatformFacts {
    PlatformFacts {
        slop: Some(16.dp()),
        long_press: Duration::from_millis(700),
        double_press: Duration::from_millis(700),
        key_repeat: KeyRepeat::new(Duration::from_millis(900), Duration::from_millis(90)),
        color_scheme: ColorScheme::Light,
        locales: vec![langid!("de")],
        layout_direction: LayoutDirection::RightToLeft,
        animation_speed: AnimationSpeed::Off,
        system_palettes: Some(system_palettes()),
        font_roles: FontRoles::default().with(FontRole::Body, &RoleFont::new("serif")),
        ..facts()
    }
}

#[cfg(test)]
mod tests;
