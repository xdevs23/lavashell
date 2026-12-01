// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::register::register;
use crate::{SettingsReporter, add_source};
use futures_lite::future;
use lavashell_actor::{Closed, mailbox};
use lavashell_core::local::LocalReport;
use lavashell_core::local::fixture::{Reported, read_report};
use lavashell_core::platform::{COLOR_SCHEME, ColorScheme};
use lavashell_desktop::build_services;

struct ReportsDarkMode;

impl DesktopSettingSource for ReportsDarkMode {
    fn watch(self: Arc<Self>, report: SettingsReporter) -> ServiceWatch {
        Box::pin(async move {
            report(LocalReport::value(&COLOR_SCHEME, ColorScheme::Dark));
        })
    }
}

#[test]
fn a_source_added_after_the_settings_register_reports_to_the_view_as_a_local() -> Result<(), Closed>
{
    let mut store = Store::default();
    register(&mut store);
    add_source(&mut store, Arc::new(ReportsDarkMode));
    let (sender, view) = mailbox::<PlatformEvent>();
    let outlet = sender.outlet(|event| event);
    for watch in
        (build_services(&store).into_iter()).flat_map(|service| service.into_watches(&outlet))
    {
        future::block_on(watch);
    }
    let reported: Vec<_> = (view.take_arrived()?.iter())
        .map(|event| match event {
            PlatformEvent::Local(report) => Some(read_report(report, &COLOR_SCHEME)),
            _ => None,
        })
        .collect();
    assert_eq!(reported, [Some(Reported::Value(ColorScheme::Dark))]);
    Ok(())
}
