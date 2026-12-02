// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::geometry::{Rect, Size};
use lavashell_core::units::Dp;
use lavashell_draw::{DrawError, PixelExtent, PixelRect};
use num_traits::ToPrimitive;

#[derive(Debug, thiserror::Error)]
pub enum CellExtentError {
    #[error("surface cells need a finite positive surface size, not {0:?}")]
    Size(Size),
    #[error("the surface size {size:?} gives no extent of cells")]
    Extent {
        size: Size,
        #[source]
        source: DrawError,
    },
}

pub(crate) fn cell_extent(size: Size) -> Result<PixelExtent, CellExtentError> {
    let cells = |length: Dp| (length.ceil().get().to_u32()).ok_or(CellExtentError::Size(size));
    PixelExtent::new(cells(size.width)?, cells(size.height)?)
        .map_err(|source| CellExtentError::Extent { size, source })
}

pub(crate) fn cell_rect(cells: PixelRect) -> Rect {
    Rect::new(
        Dp::new(cells.min_x()),
        Dp::new(cells.min_y()),
        Dp::new(cells.width()),
        Dp::new(cells.height()),
    )
}
