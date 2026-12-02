// SPDX-License-Identifier: GPL-3.0-only
use super::length_between;

#[derive(Clone, Copy, Debug)]
pub(super) struct LevelPoint {
    pub(super) point: [f64; 2],
    pub(super) gradient: [f64; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ArcBound {
    pub(super) farthest: f64,
    pub(super) bulging_toward: Option<[f64; 2]>,
}

impl ArcBound {
    const UNKNOWN: Self = Self {
        farthest: f64::INFINITY,
        bulging_toward: None,
    };
}

struct Slant {
    rise: f64,
    run: f64,
    side: f64,
}

impl Slant {
    fn of(gradient: [f64; 2], along: [f64; 2], across: [f64; 2]) -> Option<Self> {
        let length = libm::hypot(gradient[0], gradient[1]);
        let component = |axis: [f64; 2]| (gradient[0] * axis[0] + gradient[1] * axis[1]) / length;
        (length > 0.0).then(|| {
            let (rise, run) = (component(along), component(across));
            Self {
                rise: rise.abs(),
                run: run.abs(),
                side: rise * run,
            }
        })
    }

    fn steepness(&self) -> f64 {
        self.rise / self.run
    }
}

pub(super) fn arc_bound(start: LevelPoint, end: LevelPoint) -> ArcBound {
    let length = length_between(start.point, end.point);
    let along = [0, 1].map(|axis| (end.point[axis] - start.point[axis]) / length);
    let across = [-along[1], along[0]];
    let (Some(leaving), Some(arriving)) = (
        Slant::of(start.gradient, along, across),
        Slant::of(end.gradient, along, across),
    ) else {
        return ArcBound::UNKNOWN;
    };
    if leaving.side * arriving.side >= 0.0 {
        return ArcBound {
            farthest: length * 0.5 * leaving.steepness().max(arriving.steepness()),
            bulging_toward: None,
        };
    }
    let rises = leaving.rise * arriving.rise;
    let sideways = -leaving.side.signum();
    ArcBound {
        farthest: length * rises / (leaving.rise * arriving.run + leaving.run * arriving.rise),
        bulging_toward: Some(across.map(|component| component * sideways)),
    }
}
