// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod guest;
mod host;
mod host_facts;
mod refresh;
mod socket_poll;
mod wake;

pub use guest::{GuestError, serve_hosted_view, serve_hosted_view_paced};
pub use host::{
    ConnectError, GuestDetached, HostedProcess, HostedProcessReport, MalformedAccessibility,
};
pub use refresh::{FixedRate, NonZeroDuration, RefreshConfig};
