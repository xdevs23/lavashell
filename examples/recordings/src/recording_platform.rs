// SPDX-License-Identifier: GPL-3.0-only
use lavashell_test_platform::{HostBackend, TestPlatform};

pub type RecordingPlatform = TestPlatform<HostBackend>;

#[cfg(test)]
mod tests;
