// SPDX-License-Identifier: GPL-3.0-only
use super::BridgeError;
use lavashell_core::shape::Shape;
use lavashell_draw::{PathData, PositiveScalar, UnionField};
use std::cell::RefCell;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct TracedOutlines {
    traced: RefCell<Vec<TracedOutline>>,
}

struct TracedOutline {
    shape: Shape,
    pixel: PositiveScalar,
    path: Arc<PathData>,
}

impl TracedOutlines {
    pub(super) fn outline_of(
        &self,
        shape: &Shape,
        pixel: PositiveScalar,
        field: impl FnOnce() -> Result<Option<Arc<UnionField>>, BridgeError>,
    ) -> Result<Arc<PathData>, BridgeError> {
        let traced = (self.traced.borrow().iter())
            .find(|traced| traced.pixel == pixel && traced.shape == *shape)
            .map(|traced| Arc::clone(&traced.path));
        if let Some(path) = traced {
            return Ok(path);
        }
        let path = Arc::new(match field()? {
            Some(field) => field.zero_level(pixel)?,
            None => PathData::from_contours(Vec::new()),
        });
        self.traced.borrow_mut().push(TracedOutline {
            shape: shape.clone(),
            pixel,
            path: Arc::clone(&path),
        });
        Ok(path)
    }
}

#[cfg(test)]
mod tests;
