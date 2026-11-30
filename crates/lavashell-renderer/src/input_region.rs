// SPDX-License-Identifier: GPL-3.0-only

use crate::bridge::{polygon_contour, rounded_rect_contour};
use lavashell_core::geometry::{Rect, Size};
use lavashell_core::surface::SurfaceOutline;
use lavashell_core::units::{Dp, NumberError};
use lavashell_draw::{DrawError, FillRule, PathData, PixelExtent, PixelRect};
use num_traits::ToPrimitive;

#[derive(Debug, thiserror::Error)]
pub enum OutlineError {
    #[error("a surface outline has a number no path can hold")]
    Path(#[source] DrawError),
    #[error("the corner radii of a rounded surface outline are no numbers")]
    CornerRadii(#[source] NumberError),
}

#[derive(Debug, thiserror::Error)]
pub enum InputCellsError {
    #[error("input cells need a finite positive surface size, not {0:?}")]
    Size(Size),
    #[error("the surface size {size:?} gives no extent of input cells")]
    Extent {
        size: Size,
        #[source]
        source: DrawError,
    },
    #[error("the cells inside a surface outline could not be found")]
    Outline(#[source] DrawError),
}

pub fn outline_path(outline: &SurfaceOutline) -> Result<PathData, OutlineError> {
    let contours = match outline {
        SurfaceOutline::Empty => Ok(Vec::new()),
        SurfaceOutline::Contours(polygons) => (polygons.iter())
            .map(|polygon| polygon_contour(polygon.points()))
            .collect(),
        SurfaceOutline::Rounded(shape) => {
            let corners = (shape.fitted_corners()).map_err(OutlineError::CornerRadii)?;
            rounded_rect_contour(shape.rect, corners).map(|contour| vec![contour])
        }
    };
    Ok(PathData::from_contours(
        contours.map_err(OutlineError::Path)?,
    ))
}

pub fn input_cells(outline: &PathData, size: Size) -> Result<Vec<Rect>, InputCellsError> {
    let cells = |length: Dp| (length.ceil().get().to_u32()).ok_or(InputCellsError::Size(size));
    let extent = PixelExtent::new(cells(size.width)?, cells(size.height)?)
        .map_err(|source| InputCellsError::Extent { size, source })?;
    let inside =
        (outline.cells_inside(extent, FillRule::EvenOdd)).map_err(InputCellsError::Outline)?;
    Ok(inside.into_iter().map(cell_rect).collect())
}

fn cell_rect(cells: PixelRect) -> Rect {
    Rect::new(
        Dp::new(cells.min_x()),
        Dp::new(cells.min_y()),
        Dp::new(cells.width()),
        Dp::new(cells.height()),
    )
}

#[cfg(test)]
mod tests;
