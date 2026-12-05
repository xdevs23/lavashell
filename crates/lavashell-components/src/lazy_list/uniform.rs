// SPDX-License-Identifier: GPL-3.0-only
use super::{LazyItems, LazyList, PlacedItem, Placement, Window};
use lavashell_core::numbers::{count_f64, whole_count};
use lavashell_core::prelude::*;
use lavashell_core::view::CompositionError;
use std::{hash::Hash, ops::Range};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Cells {
    pub height: PositiveDp,
    pub min_width: Option<PositiveDp>,
    pub gap: NonNegativeDp,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct UniformPlacement {
    count: usize,
    cells: Cells,
    pixel: Dp,
}

impl UniformPlacement {
    fn grid(self, viewport: Size) -> Result<ItemGrid, NumberError> {
        ItemGrid::new(viewport, self.count, self.cells, self.pixel)
    }
}

#[derive(Clone)]
pub(super) struct Uniform {
    in_view: Derived<Result<Range<usize>, NumberError>>,
}

impl Uniform {
    pub fn new(scroll: &ScrollState, placement: State<Option<Placement>>) -> Self {
        let in_view = scroll.select(move |view| match placement.get() {
            Some(Placement::Uniform(placed)) => placed.grid(view.viewport)?.in_view(view.offset),
            Some(Placement::Measured) | None => Ok(0..0),
        });
        Self { in_view }
    }
}

struct ItemGrid {
    count: usize,
    columns: usize,
    pitch: Dp,
    height: Dp,
    width: Dp,
    gap: Dp,
    extent: Dp,
    visible: Dp,
}

impl ItemGrid {
    fn new(viewport: Size, count: usize, cells: Cells, pixel: Dp) -> Result<Self, NumberError> {
        let gap = cells.gap.get();
        let fit = cells.min_width.map_or(1.0, |min_width| {
            let width = min_width.get().max(pixel);
            ((viewport.width + gap) / (width + gap)).floor().max(1.0)
        });
        let columns = whole_count(fit)?;
        let height = cells.height.get().max(pixel);
        let pitch = height + gap;
        let extent = (pitch * count_f64(count.div_ceil(columns))? - gap).max(Dp::ZERO);
        Ok(Self {
            count,
            columns,
            pitch,
            height,
            gap,
            width: ((viewport.width - gap * (fit - 1.0)) / fit).max(Dp::ZERO),
            extent,
            visible: viewport.height,
        })
    }

    fn top(&self, row: usize) -> Result<Dp, NumberError> {
        Ok(self.pitch * count_f64(row)?)
    }

    fn offset(&self, index: usize) -> Result<Point, NumberError> {
        let left = (self.width + self.gap) * count_f64(index % self.columns)?;
        Ok(Point::new(left, self.top(index / self.columns)?))
    }

    fn in_view(&self, offset: Dp) -> Result<Range<usize>, NumberError> {
        let offset = offset.clamp(Dp::ZERO, (self.extent - self.visible).max(Dp::ZERO));
        let first = whole_count((offset / self.pitch).floor())?;
        let last = whole_count(((offset + self.visible) / self.pitch).ceil())?;
        Ok(first..last.max(first + 1).min(self.count.div_ceil(self.columns)))
    }

    fn rows_in(&self, length: Dp) -> Result<usize, NumberError> {
        whole_count((length / self.pitch).ceil())
    }

    fn items(&self, rows: &Range<usize>, overscan: usize) -> Range<usize> {
        let first_row = rows.start.saturating_sub(overscan);
        let end_row = rows.end.saturating_add(overscan);
        let item = |row: usize| row.saturating_mul(self.columns).min(self.count);
        item(first_row)..item(end_row)
    }
}

impl<K: Clone + Eq + Hash + 'static> LazyList<K> {
    pub(super) fn place_uniform(
        &self,
        items: &LazyItems<'_, K>,
        cells: Cells,
        pixel: Dp,
    ) -> Result<Window<K>, CompositionError> {
        let count = items.count;
        let grid = ItemGrid::new(self.scroll.viewport(), count, cells, pixel)?;
        let placement = UniformPlacement {
            count,
            cells,
            pixel,
        };
        self.placement
            .set_if_changed(Some(Placement::Uniform(placement)));
        if let Some(index) = self.take_reveal(count, || self.has_viewport()) {
            let top = grid.top(index / grid.columns)?;
            self.scroll.reveal(top, top + grid.height);
        }
        let offset = self.scroll.peek_offset();
        let overscan = self
            .window
            .overscan(offset, grid.rows_in(grid.visible)?, |previous| {
                grid.rows_in((offset - previous).abs())
            })?;
        let shown = grid.items(&self.uniform.in_view.get()?, overscan);
        let bindings = self.pool.bind(count, items.requested(shown), |_| {
            Size::new(grid.width, grid.height)
        })?;
        let placed = (bindings.into_iter())
            .map(|item| {
                let at = grid.offset(item.index)?;
                let frame = Modifier::new().size(grid.width, grid.height);
                Ok(PlacedItem {
                    frame: frame.offset(at.x, at.y),
                    item,
                })
            })
            .collect::<Result<_, NumberError>>()?;
        Ok(Window {
            count,
            columns: grid.columns,
            extent: grid.extent,
            items: placed,
            arrangement: Arrangement::Overlay,
            content: Modifier::new(),
        })
    }
}
