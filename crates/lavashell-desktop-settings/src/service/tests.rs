// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::register::register;
use crate::{SettingsReporter, add_source};
use lavashell_actor::{Closed, mailbox};
use lavashell_core::local::LocalReport;
use lavashell_core::platform::{COLOR_SCHEME, ColorScheme};
use lavashell_desktop::{DesktopServices, ServicesStartError};
use lavashell_test_fixtures::{FrameFailure, Reported, read_report};

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Start(#[from] ServicesStartError),
    #[error(transparent)]
    View(#[from] Closed),
    #[error(transparent)]
    Frame(#[from] FrameFailure),
    #[error("the view received an event that is not the report of a local")]
    NotALocalReport,
}

struct ReportsDarkMode;

impl DesktopSettingSource for ReportsDarkMode {
    fn watch(self: Arc<Self>, report: SettingsReporter) -> ServiceWatch {
        Box::pin(async move {
            report(LocalReport::value(&COLOR_SCHEME, ColorScheme::Dark));
        })
    }
}

#[test]
fn a_source_added_after_the_settings_register_reports_to_the_view_as_a_local()
-> Result<(), TestError> {
    let mut store = Store::default();
    register(&mut store);
    add_source(&mut store, Arc::new(ReportsDarkMode));
    let (sender, view) = mailbox::<PlatformEvent>();
    let outlet = sender.outlet(|event| event);
    drop(sender);
    let arrived = DesktopServices::set_up(&store).watch_while(outlet, || view.take())??;
    let reported = (arrived.iter())
        .map(|event| match event {
            PlatformEvent::Local(report) => Ok(read_report(report, &COLOR_SCHEME)?),
            _ => Err(TestError::NotALocalReport),
        })
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(reported, [Reported::Value(ColorScheme::Dark)]);
    Ok(())
}
