// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::appearance::NAMESPACE;
use crate::test_error::TestError;
use futures_lite::future::block_on;
use lavashell_actor::mailbox;
use lavashell_core::local::LocalReport;
use lavashell_core::platform::{COLOR_SCHEME, ColorScheme};
use lavashell_desktop::DesktopServices;
use lavashell_platform::PlatformEvent;
use lavashell_test_fixtures::test_portal::TestSettingsPortal;
use lavashell_test_fixtures::{Reported, read_report, test_bus};
use std::collections::HashMap;
use zbus::zvariant::OwnedValue;

const REPORTED_LOCALS: usize = 3;

fn local_report(event: PlatformEvent) -> Result<LocalReport, TestError> {
    match event {
        PlatformEvent::Local(report) => Ok(report),
        _ => Err(TestError::NotALocalReport),
    }
}

#[test]
fn register_adds_the_appearance_source_that_reports_the_portal_color_scheme_to_the_view()
-> Result<(), TestError> {
    test_bus::run(&["DBUS_SESSION_BUS_ADDRESS"], || {
        let _portal_served_for_the_test = block_on(
            TestSettingsPortal {
                read_all_reply: Ok(HashMap::from([(
                    NAMESPACE.to_owned(),
                    HashMap::from([("color-scheme".to_owned(), OwnedValue::from(1u32))]),
                )])),
                changed_before_reply: Vec::new(),
            }
            .serve(),
        )?;
        let mut store = Store::default();
        lavashell_desktop_settings::register::register(&mut store);
        register(&mut store);
        let (sender, view) = mailbox::<PlatformEvent>();
        let outlet = sender.outlet(|event| event);
        drop(sender);
        let reports = DesktopServices::set_up(&store).watch_while(outlet, || {
            let mut reports = Vec::new();
            while reports.len() < REPORTED_LOCALS {
                for event in view.take()? {
                    reports.push(local_report(event)?);
                }
            }
            Ok::<_, TestError>(reports)
        })??;
        let color_schemes = (reports.iter())
            .map(|report| read_report(report, &COLOR_SCHEME))
            .collect::<Result<Vec<_>, _>>()?;
        let reported: Vec<_> = (color_schemes.into_iter())
            .filter(|reading| *reading != Reported::OtherLocal)
            .collect();
        assert_eq!(reported, [Reported::Value(ColorScheme::Dark)]);
        Ok(())
    })
}
