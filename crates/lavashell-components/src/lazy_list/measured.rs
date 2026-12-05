// SPDX-License-Identifier: GPL-3.0-only
use super::{ContentKind, LazyItem, LazyItems, LazyList, PlacedItem, Placement, Window};
use lavashell_core::prelude::*;
use lavashell_core::view::CompositionError;
use measured_rows::{MeasuredRows, RowKeys, RowShape};
use scroll_anchor::{ScrollAnchor, ScrollMode};
use std::{cell::RefCell, hash::Hash, ops::RangeInclusive, rc::Rc};

mod height_index;
mod measured_rows;
mod scroll_anchor;

struct RowReport<K> {
    key: K,
    size: Size,
    mode: ScrollMode,
}

pub(super) struct Measured<K> {
    rows: State<MeasuredRows<K>>,
    anchor: Rc<RefCell<ScrollAnchor>>,
    reports: Rc<RefCell<Vec<RowReport<K>>>>,
    in_view: Derived<RangeInclusive<usize>>,
    pub at_end: Derived<bool>,
}

impl<K> Clone for Measured<K> {
    fn clone(&self) -> Self {
        Self {
            rows: self.rows.clone(),
            anchor: self.anchor.clone(),
            reports: self.reports.clone(),
            in_view: self.in_view.clone(),
            at_end: self.at_end.clone(),
        }
    }
}

impl<K: 'static> Measured<K> {
    pub fn new(scroll: &ScrollState) -> Self {
        let rows = State::new(MeasuredRows::new());
        let heights = rows.clone();
        let in_view = scroll.select(move |view| {
            heights
                .with(|rows| rows.find(view.offset)..=rows.find(view.offset + view.viewport.height))
        });
        let heights = rows.clone();
        let at_end = scroll.select(move |view| {
            heights.with(|rows| rows.total() - view.viewport.height - view.offset < rows.pixel())
        });
        Self {
            rows,
            anchor: Rc::default(),
            reports: Rc::default(),
            in_view,
            at_end,
        }
    }
}

struct LaidOut<K> {
    extent: Dp,
    count: usize,
    mode: ScrollMode,
    bindings: Vec<LazyItem<K>>,
    leading: Dp,
}

impl<K: 'static> LazyList<K> {
    fn measured_rows_are_laid_out(&self) -> bool {
        let content = self.scroll.content().height;
        (self.measured.rows).peek_with(|rows| rows.same_length(content, rows.total()))
    }

    fn reveal_measured(&self, position: usize) {
        let span = self.measured.rows.peek_with(|rows| {
            (position < rows.len()).then(|| (rows.prefix(position), rows.end_of(position)))
        });
        if let Some((start, end)) = span {
            self.scroll.reveal(start, end);
            let offset = self.scroll.peek_offset();
            self.measured.anchor.borrow_mut().reveal(position, offset);
        }
    }

    pub(super) fn jump_to_measured_end(&self) {
        let total = self.measured.rows.peek_with(MeasuredRows::total);
        self.scroll
            .jump_to((total - self.scroll.viewport().height).max(Dp::ZERO));
    }
}

impl<K: Clone + Eq + Hash + 'static> LazyList<K> {
    fn use_keys(&self, keys: Vec<K>) -> Result<(), CompositionError> {
        let rows = &self.measured.rows;
        if rows.peek_with(|rows| rows.has_keys(&keys)) {
            return Ok(());
        }
        let keys = RowKeys::new(keys)?;
        rows.update(|rows| rows.replace_keys(keys));
        self.measured.anchor.borrow_mut().reset();
        Ok(())
    }

    fn use_pixel(&self, pixel: Dp) {
        let rows = &self.measured.rows;
        if rows.peek_with(|rows| rows.pixel() != pixel) {
            rows.update(|rows| rows.set_pixel(pixel));
        }
    }

    fn measured(&self, key: &K, shape: RowShape, measured: Dp, mode: ScrollMode) {
        let Measured { rows, anchor, .. } = &self.measured;
        let Some((slot, height)) = rows.peek_with(|rows| rows.accepted(key, shape, measured))
        else {
            return;
        };
        rows.update(|rows| {
            let mut anchor = anchor.borrow_mut();
            let top = anchor.top(rows);
            rows.measure(slot, height);
            match mode {
                ScrollMode::FollowEnd => {
                    let end = rows.total() - self.scroll.viewport().height;
                    anchor.follow_end(end.max(Dp::ZERO));
                }
                ScrollMode::KeepPosition => {
                    let shift = anchor.top(rows) - top;
                    anchor.shift(shift, || self.scroll.offset());
                }
            }
        });
    }

    fn has_shape(&self, shape: RowShape) -> bool {
        (self.measured.rows).peek_with(|rows| rows.has_shape(shape))
    }

    fn reanchor(&self, shape: RowShape) {
        let Measured { rows, anchor, .. } = &self.measured;
        let offset = self.scroll.peek_offset();
        let anchored = rows.update(|rows| {
            let slot = rows.find(offset);
            let inside = offset - rows.prefix(slot);
            rows.change_shape(shape);
            let anchored = rows.prefix(slot) + inside;
            anchor.borrow_mut().reanchor(slot, anchored);
            anchored
        });
        self.scroll.jump_to(anchored);
    }

    fn anchor_at_scroll(&self) {
        let offset = self.scroll.peek_offset();
        (self.measured.rows)
            .peek_with(|rows| self.measured.anchor.borrow_mut().observe(rows, offset));
    }

    fn settle_scroll(&self, content: Size, gap: Dp) {
        let shape = RowShape {
            width: content.width,
            gap,
        };
        let reshaped = !self.has_shape(shape);
        if reshaped {
            self.reanchor(shape);
        }
        let reports = self.measured.reports.take();
        for RowReport { key, size, mode } in reports {
            let laid_out = RowShape {
                width: size.width,
                gap,
            };
            let mode = if reshaped {
                ScrollMode::KeepPosition
            } else {
                mode
            };
            self.measured(&key, laid_out, size.height, mode);
        }
        let content = content.height;
        let Measured { rows, anchor, .. } = &self.measured;
        let (settled, revealed) = rows.peek_with(|rows| {
            let mut anchor = anchor.borrow_mut();
            let laid_out = rows.same_length(content, rows.total());
            (
                anchor.settle(rows, content),
                anchor.revealed_span(rows).filter(|_| laid_out),
            )
        });
        if let Some(offset) = settled {
            self.scroll.jump_to(offset);
        }
        if let Some((start, end)) = revealed {
            self.scroll.reveal(start, end);
            anchor.borrow_mut().moved_to(self.scroll.peek_offset());
        }
    }

    fn scroll_mode(&self, kind: ContentKind, shape_changed: bool) -> ScrollMode {
        let follows = self.measured.anchor.borrow().follows();
        let laid_out = self.has_viewport();
        let following = kind.follows_end_from_start() || self.scroll.peek_offset() > Dp::ZERO;
        if follows || (!shape_changed && laid_out && following && self.measured.at_end.get()) {
            ScrollMode::FollowEnd
        } else {
            ScrollMode::KeepPosition
        }
    }

    fn lay_out_rows(
        &self,
        items: &LazyItems<'_, K>,
        shape: RowShape,
        shape_changed: bool,
        viewport: Viewport,
    ) -> Result<LaidOut<K>, CompositionError> {
        self.measured.rows.with(|rows| {
            let mode = self.scroll_mode(items.kind, shape_changed);
            let (first, in_view) = self.measured.in_view.get().into_inner();
            let last = if items.kind.composes_all_for_content_size(viewport) {
                rows.len().saturating_sub(1)
            } else {
                in_view
            };
            let offset = self.scroll.peek_offset();
            let overscan = self.window.overscan(offset, last - first + 1, |previous| {
                Ok(first.abs_diff(rows.find(previous)))
            })?;
            let start = first.saturating_sub(overscan);
            let end = (last + 1 + overscan).min(rows.len());
            let bindings = self
                .pool
                .bind(rows.len(), items.requested(start..end), |slot| {
                    Size::new(shape.width, rows.height(slot))
                })?;
            Ok::<_, CompositionError>(LaidOut {
                extent: rows.total(),
                count: rows.len(),
                mode,
                bindings,
                leading: rows.prefix(start),
            })
        })
    }

    pub(super) fn place_measured(
        &self,
        items: &LazyItems<'_, K>,
        gap: Dp,
        viewport: Viewport,
    ) -> Result<Window<K>, CompositionError> {
        self.placement.set_if_changed(Some(Placement::Measured));
        self.use_keys((0..items.count).map(&items.key).collect())?;
        self.use_pixel(viewport.pixel());
        let laid_out = || self.has_viewport() && self.measured_rows_are_laid_out();
        if let Some(index) = self.take_reveal(items.count, laid_out) {
            self.reveal_measured(index);
        }
        let width = (self.measured.rows).peek_with(|rows| rows.shape().width);
        let shape = RowShape { width, gap };
        let shape_changed = !self.has_shape(shape);
        if shape_changed {
            self.reanchor(shape);
        }
        self.anchor_at_scroll();
        let LaidOut {
            extent,
            count,
            mode,
            bindings,
            leading,
        } = self.lay_out_rows(items, shape, shape_changed, viewport)?;
        let placed = (bindings.into_iter())
            .map(|item| {
                let (reports, key) = (self.measured.reports.clone(), item.key.clone());
                let frame = Modifier::new().fill_max_width().on_measure(move |size| {
                    let key = key.clone();
                    reports.borrow_mut().push(RowReport { key, size, mode });
                });
                PlacedItem { item, frame }
            })
            .collect();
        let settling = self.clone();
        let before = Insets {
            top: leading,
            ..Insets::default()
        };
        let content = (Modifier::new().insets(before).gap(gap))
            .on_measure(move |size| settling.settle_scroll(size, gap));
        Ok(Window {
            count,
            columns: 1,
            extent,
            items: placed,
            arrangement: Axis::Vertical.into(),
            content,
        })
    }
}

#[cfg(test)]
#[path = "../tests/measured_recycling.rs"]
mod tests;
