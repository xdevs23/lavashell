// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

pub mod steps;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StandInSampling {
    Decoded,
    Converted,
}
