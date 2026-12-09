// SPDX-License-Identifier: GPL-3.0-only
use crate::error::Error;
use crate::{CopyKey, copy};
use lavashell::prelude::*;
use lavashell_example_support::{
    ExampleArguments, TEAL_PALETTE, TealPalette, Theme, ThemeSwitchColors,
};
use lavashell_hosting::{FixedRate, HostedProcess, HostedProcessReport, RefreshConfig};
use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};

const GRAFT_SIZE: Size = Size::new(Dp::new(320.0), Dp::new(220.0));

#[derive(Clone, Copy, PartialEq, Eq)]
enum GuestStatus {
    Starting,
    Live,
    Lost,
}

impl GuestStatus {
    const fn copy_key(self) -> CopyKey {
        match self {
            Self::Starting => CopyKey::Starting,
            Self::Live => CopyKey::Showing,
            Self::Lost => CopyKey::Lost,
        }
    }

    fn describe(self, process: u32) -> String {
        copy(self.copy_key()).replace("{process}", &process.to_string())
    }
}

pub fn run(arguments: &ExampleArguments, refresh: Option<RefreshConfig>) -> Result<(), Error> {
    let theme = Theme::new(arguments.theme())?;
    let (host_end, guest_end) = UnixStream::pair().map_err(Error::CreateSocket)?;
    let executable = std::env::current_exe().map_err(Error::FindExecutable)?;
    let mut command = Command::new(executable);
    let _command = command.arg("--guest");
    if let Some(config) = refresh {
        let value = match config {
            RefreshConfig::Variable => "variable".to_owned(),
            RefreshConfig::Fixed(FixedRate::Display) => "display".to_owned(),
            RefreshConfig::Fixed(FixedRate::Interval(interval)) => {
                interval.get().as_millis().to_string()
            }
        };
        let _command = command.args(["--refresh", &value]);
    }
    let mut guest = command
        .stdin(Stdio::from(OwnedFd::from(guest_end)))
        .spawn()
        .map_err(Error::SpawnGuest)?;
    let mut app = arguments.app()?;
    let status = State::new(GuestStatus::Starting);
    let reporting = status.clone();
    let observer = move |report: HostedProcessReport<'_>| {
        let reported = match report {
            HostedProcessReport::SceneArrived(_)
            | HostedProcessReport::AccessibilityArrived(_)
            | HostedProcessReport::SurfaceUpdated(_) => GuestStatus::Live,
            HostedProcessReport::Detached(_) => GuestStatus::Lost,
        };
        if reporting.get() != reported {
            reporting.set(reported);
        }
    };
    let process =
        HostedProcess::connect(&app.hosted_views(), host_end, observer).map_err(Error::Connect)?;
    let shown = guest.id();
    let window = Window::new(copy(CopyKey::Title), "lavashell.hosted-view");
    app.window(window, move |ui| {
        host(ui, &theme, &process, status.get().describe(shown));
    })?;
    lavashell_example_support::run(app)?;
    finish_guest(&mut guest)
}

fn finish_guest(guest: &mut Child) -> Result<(), Error> {
    let options = WaitIdOptions::EXITED | WaitIdOptions::STOPPED | WaitIdOptions::NOWAIT;
    let status = waitid(WaitId::Pid(Pid::from_child(guest)), options)
        .map_err(|error| Error::WaitForGuest(error.into()))?;
    if status.is_some_and(|state| state.stopped()) {
        guest.kill().map_err(Error::WaitForGuest)?;
        guest.wait().map_err(Error::WaitForGuest).map(drop)?;
        return Ok(());
    }
    let ended = guest.wait().map_err(Error::WaitForGuest)?;
    if ended.success() {
        Ok(())
    } else {
        Err(Error::GuestFailed(ended))
    }
}

fn host(ui: &mut Ui, theme: &Theme, process: &HostedProcess, status: String) {
    theme.provide(ui, &TEAL_PALETTE, TealPalette::of, |ui| {
        let colors = ui.local(&TEAL_PALETTE);
        let page = Modifier::new()
            .gap(16.dp())
            .align_items(Align::Center)
            .fill_max_width()
            .fill_max_height()
            .background(colors.background)
            .padding(32.dp());
        ui.column(page, |ui| {
            ui.row(Modifier::new().fill_max_width(), |ui| {
                ui.space(Modifier::new());
                theme.switch(
                    ui,
                    ThemeSwitchColors {
                        ink: colors.muted,
                        accent: colors.accent,
                    },
                );
            });
            let scheme = theme.scheme(ui);
            ui.provide(&COLOR_SCHEME, scheme, |ui| {
                process.graft(ui, GRAFT_SIZE, Modifier::new().clip(16.dp()));
            });
            ui.text(status, Modifier::new().color(colors.muted));
        });
    });
}
