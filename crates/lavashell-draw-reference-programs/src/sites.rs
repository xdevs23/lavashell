// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{
    AffineTransform, DrawError, ScalarError, VectorPoint, WorkingImage, WorkingPixel,
    whole_number_at_or_below,
};

#[derive(Clone, Copy, Debug)]
pub struct ProgramPlacement {
    local_from_device: AffineTransform,
    device_from_local: AffineTransform,
}

impl ProgramPlacement {
    pub fn new(local_from_device: AffineTransform) -> Result<Self, DrawError> {
        Ok(Self {
            local_from_device,
            device_from_local: local_from_device.inverse()?,
        })
    }

    fn local_at(self, x: u32, y: u32) -> Result<VectorPoint, ScalarError> {
        let centre = |pixel: u32| f64::from(pixel) + 0.5;
        let (x, y) = (self.local_from_device).apply(centre(x), centre(y));
        VectorPoint::new(x, y)
    }
}

pub struct ProgramSite<'input> {
    pub x: u32,
    pub y: u32,
    pub(super) placement: ProgramPlacement,
    pub(super) input: &'input WorkingImage,
}

impl ProgramSite<'_> {
    pub fn local(&self) -> Result<VectorPoint, ScalarError> {
        self.placement.local_at(self.x, self.y)
    }

    #[must_use]
    pub fn input(&self) -> WorkingPixel {
        self.input.pixel(self.x, self.y)
    }

    pub fn input_at(&self, local: VectorPoint) -> Result<WorkingPixel, ScalarError> {
        let (x, y) = (self.placement.device_from_local).apply(local.x(), local.y());
        sample_linear(self.input, x, y)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CoverageSite {
    pub x: u32,
    pub y: u32,
    pub(super) placement: ProgramPlacement,
}

impl CoverageSite {
    pub fn local(&self) -> Result<VectorPoint, ScalarError> {
        self.placement.local_at(self.x, self.y)
    }
}

fn sample_linear(image: &WorkingImage, x: f64, y: f64) -> Result<WorkingPixel, ScalarError> {
    let extent = image.extent();
    let (columns, rows) = (
        linear_taps(x, extent.width())?,
        linear_taps(y, extent.height())?,
    );
    let row = |y: u32| {
        let [(left, left_weight), (right, right_weight)] = columns;
        image.pixel(left, y) * left_weight + image.pixel(right, y) * right_weight
    };
    let [(top, top_weight), (bottom, bottom_weight)] = rows;
    Ok(row(top) * top_weight + row(bottom) * bottom_weight)
}

fn linear_taps(position: f64, size: u32) -> Result<[(u32, f64); 2], ScalarError> {
    let last = size - 1;
    let centred = (position - 0.5).clamp(0.0, f64::from(last));
    let low = whole_number_at_or_below(centred, last).ok_or(ScalarError::NotFinite(position))?;
    let high = low.saturating_add(1).min(last);
    let fraction = centred - f64::from(low);
    Ok([(low, 1.0 - fraction), (high, fraction)])
}
