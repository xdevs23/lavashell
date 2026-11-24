// SPDX-License-Identifier: GPL-3.0-only
use std::iter::Sum;
use std::ops::{Add, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Percent {
    ten_thousandths: i32,
}

impl Percent {
    pub const DECIMALS: u32 = 4;
    const TEN_THOUSANDTHS: i32 = 10_i32.pow(Self::DECIMALS);
    pub const ZERO: Self = Self::from_ten_thousandths(0);
    pub const WHOLE: Self = Self::from_percent(100);

    #[must_use]
    pub const fn from_ten_thousandths(ten_thousandths: i32) -> Self {
        Self { ten_thousandths }
    }

    #[must_use]
    pub const fn from_percent(percent: i32) -> Self {
        Self::from_ten_thousandths(percent * Self::TEN_THOUSANDTHS)
    }

    #[must_use]
    pub const fn ten_thousandths(self) -> i32 {
        self.ten_thousandths
    }

    #[must_use]
    pub fn share_of_whole(self) -> f64 {
        f64::from(self.ten_thousandths) / f64::from(Self::WHOLE.ten_thousandths)
    }

    #[must_use]
    pub fn is_negative(self) -> bool {
        self.ten_thousandths < 0
    }

    #[must_use]
    pub fn abs(self) -> Self {
        Self::from_ten_thousandths(self.ten_thousandths.abs())
    }
}

impl Add for Percent {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::from_ten_thousandths(self.ten_thousandths + other.ten_thousandths)
    }
}

impl Sub for Percent {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::from_ten_thousandths(self.ten_thousandths - other.ten_thousandths)
    }
}

impl Sum for Percent {
    fn sum<I: Iterator<Item = Self>>(percents: I) -> Self {
        percents.fold(Self::ZERO, Add::add)
    }
}
