// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::geometry::{Rect, Size};
use lavashell_core::surface::SurfaceOutline;
use lavashell_draw::PathData;
use lavashell_renderer::{InputCellsError, OutlineError, input_cells, outline_path};

pub(crate) struct ShapeGeometry {
    pub input_cells: Vec<Rect>,
    pub clip: PathData,
}

#[derive(Debug, thiserror::Error)]
pub enum ShapeGeometryError {
    #[error("the path of a window shape could not be built")]
    Path(#[source] OutlineError),
    #[error("the input region of a window shape could not be computed")]
    Input(#[source] InputCellsError),
}

impl ShapeGeometry {
    pub fn new(outline: &SurfaceOutline, size: Size) -> Result<Self, ShapeGeometryError> {
        let clip = outline_path(outline).map_err(ShapeGeometryError::Path)?;
        let input_cells = input_cells(&clip, size).map_err(ShapeGeometryError::Input)?;
        Ok(Self { input_cells, clip })
    }
}
