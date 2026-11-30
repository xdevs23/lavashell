// SPDX-License-Identifier: GPL-3.0-only
use std::cmp::Ordering;
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AxisTag(pub [u8; 4]);

#[derive(Clone, Copy, Debug)]
pub struct AxisSetting {
    pub axis: AxisTag,
    pub value: f32,
}

impl AxisTag {
    pub const WEIGHT: Self = Self(*b"wght");
    pub const WIDTH: Self = Self(*b"wdth");
    pub const ITALIC: Self = Self(*b"ital");
    pub const SLANT: Self = Self(*b"slnt");
}

impl Ord for AxisSetting {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.axis.cmp(&other.axis)).then(self.value.total_cmp(&other.value))
    }
}

impl PartialOrd for AxisSetting {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for AxisSetting {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for AxisSetting {}

impl Hash for AxisSetting {
    fn hash<State: Hasher>(&self, state: &mut State) {
        self.axis.hash(state);
        self.value.to_bits().hash(state);
    }
}
