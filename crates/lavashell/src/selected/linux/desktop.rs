// SPDX-License-Identifier: GPL-3.0-only
mod display_with_desktop;

pub type Platform = display_with_desktop::DisplayWithDesktop<lavashell_wayland::Wayland>;
