// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::geometry::AffineTransform;
use crate::path::{FLATTENING_TOLERANCE_PX, PathData};
use crate::scalar::PositiveScalar;
use lavashell_enum_values::enum_with_values;
use std::f64::consts::SQRT_2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StrokeJoin {
    Round,
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum StrokeCap {
        Butt,
        Round,
        Square,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub width: PositiveScalar,
    pub join: StrokeJoin,
    pub cap: StrokeCap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct StrokeKey {
    width: u64,
    join: StrokeJoin,
    cap: StrokeCap,
}

impl Stroke {
    pub(crate) fn reach(self) -> f64 {
        let cap = match self.cap {
            StrokeCap::Square => SQRT_2,
            StrokeCap::Butt | StrokeCap::Round => 1.0,
        };
        0.5 * self.width.get() * cap
    }

    pub(crate) fn key(self) -> StrokeKey {
        StrokeKey {
            width: self.width.get().to_bits(),
            join: self.join,
            cap: self.cap,
        }
    }

    pub(crate) fn outline_of(
        self,
        path: &PathData,
        transform: AffineTransform,
    ) -> Result<PathData, DrawError> {
        PathData::from_kurbo(&kurbo::stroke(
            path.kurbo_elements(),
            &self.to_kurbo(),
            &kurbo::StrokeOpts::default(),
            FLATTENING_TOLERANCE_PX / transform.largest_stretch_bound(),
        ))
    }

    fn to_kurbo(self) -> kurbo::Stroke {
        let stroke = kurbo::Stroke::new(self.width.get()).with_caps(match self.cap {
            StrokeCap::Butt => kurbo::Cap::Butt,
            StrokeCap::Round => kurbo::Cap::Round,
            StrokeCap::Square => kurbo::Cap::Square,
        });
        match self.join {
            StrokeJoin::Round => stroke.with_join(kurbo::Join::Round),
        }
    }
}
