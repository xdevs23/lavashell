// SPDX-License-Identifier: GPL-3.0-only
use lavashell_platform::{CreateRefusal, OutputId, PanelRole, Role, WindowPlacement, WindowRole};

#[derive(Debug, PartialEq)]
pub(super) enum PlacedRole<'a, O> {
    Window(&'a WindowRole, PlacedWindow<O>),
    Panel(&'a PanelRole, Option<O>),
    Lock(O),
}

impl<'a, O> PlacedRole<'a, O> {
    pub(super) fn place(
        role: &'a Role,
        mut find_output: impl FnMut(OutputId) -> Option<O>,
    ) -> Result<Self, CreateRefusal> {
        let mut known_output =
            |output| find_output(output).ok_or(CreateRefusal::UnknownOutput(output));
        Ok(match role {
            Role::Window(window) => Self::Window(
                window,
                match window.placement {
                    WindowPlacement::Windowed => PlacedWindow::Windowed,
                    WindowPlacement::Fullscreen { output } => {
                        PlacedWindow::Fullscreen(output.map(&mut known_output).transpose()?)
                    }
                },
            ),
            Role::Panel(panel) => {
                Self::Panel(panel, panel.output.map(&mut known_output).transpose()?)
            }
            Role::Lock { output } => Self::Lock(known_output(*output)?),
        })
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum PlacedWindow<O> {
    Windowed,
    Fullscreen(Option<O>),
}

#[cfg(test)]
mod tests;
