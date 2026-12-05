// SPDX-License-Identifier: GPL-3.0-only
use content_kind::ContentKind;
use holder_pool::HolderPool;
use lavashell_core::prelude::*;
use measured::Measured;
use scroll_window::ScrollWindow;
use std::hash::Hash;
use uniform::{Cells, Uniform, UniformPlacement};

mod content_kind;
mod holder_pool;
mod measured;
mod scroll_window;
mod uniform;

pub use holder_pool::{Generation, HolderId, LazyItem, LazyListStats, ViewTypeId};

#[derive(Clone, Copy, Debug, PartialEq)]
enum ItemSizing {
    Measured,
    Uniform {
        height: PositiveDp,
        min_width: Option<PositiveDp>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LazyLayout {
    sizing: ItemSizing,
    gap: NonNegativeDp,
}

impl LazyLayout {
    #[must_use]
    pub fn measured() -> Self {
        Self {
            sizing: ItemSizing::Measured,
            gap: NonNegativeDp::ZERO,
        }
    }

    #[must_use]
    pub fn list(item_height: PositiveDp) -> Self {
        Self {
            sizing: ItemSizing::Uniform {
                height: item_height,
                min_width: None,
            },
            gap: NonNegativeDp::ZERO,
        }
    }

    #[must_use]
    pub fn grid(item_height: PositiveDp, min_item_width: PositiveDp) -> Self {
        Self {
            sizing: ItemSizing::Uniform {
                height: item_height,
                min_width: Some(min_item_width),
            },
            gap: NonNegativeDp::ZERO,
        }
    }

    #[must_use]
    pub fn gap(self, gap: NonNegativeDp) -> Self {
        Self { gap, ..self }
    }
}

pub struct LazyItems<'a, K> {
    count: usize,
    key: Box<dyn Fn(usize) -> K + 'a>,
    view_type: Box<dyn Fn(usize) -> ViewTypeId + 'a>,
    kind: ContentKind,
}

impl<'a, K: 'a> LazyItems<'a, K> {
    pub fn rows(count: usize, key: impl Fn(usize) -> K + 'a) -> Self {
        Self {
            count,
            key: Box::new(key),
            view_type: Box::new(|_| ViewTypeId::default()),
            kind: ContentKind::Rows,
        }
    }

    pub fn sections(keys: &'a [K]) -> Self
    where
        K: Clone,
    {
        Self {
            count: keys.len(),
            key: Box::new(|index| keys[index].clone()),
            view_type: Box::new(|_| ViewTypeId::default()),
            kind: ContentKind::Sections,
        }
    }

    #[must_use]
    pub fn view_types(self, view_type: impl Fn(usize) -> ViewTypeId + 'a) -> Self {
        Self {
            view_type: Box::new(view_type),
            ..self
        }
    }

    fn requested(&self, indices: std::ops::Range<usize>) -> Vec<(usize, K, ViewTypeId)> {
        indices
            .map(|index| (index, (self.key)(index), (self.view_type)(index)))
            .collect()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Placement {
    Uniform(UniformPlacement),
    Measured,
}

struct Window<K> {
    count: usize,
    columns: usize,
    extent: Dp,
    items: Vec<PlacedItem<K>>,
    arrangement: Arrangement,
    content: Modifier,
}

struct PlacedItem<K> {
    item: LazyItem<K>,
    frame: Modifier,
}

pub struct LazyList<K> {
    pub scroll: ScrollState,
    pool: HolderPool<K>,
    window: ScrollWindow,
    placement: State<Option<Placement>>,
    scrolled_to_end: Derived<bool>,
    uniform: Uniform,
    measured: Measured<K>,
    pending_reveal: State<Option<usize>>,
}

impl<K> Clone for LazyList<K> {
    fn clone(&self) -> Self {
        Self {
            scroll: self.scroll.clone(),
            pool: self.pool.clone(),
            window: self.window.clone(),
            placement: self.placement.clone(),
            scrolled_to_end: self.scrolled_to_end.clone(),
            uniform: self.uniform.clone(),
            measured: self.measured.clone(),
            pending_reveal: self.pending_reveal.clone(),
        }
    }
}

impl<K: 'static> Default for LazyList<K> {
    fn default() -> Self {
        let scroll = ScrollState::new(Axis::Vertical);
        let placement = State::new(None);
        Self {
            pool: HolderPool::default(),
            window: ScrollWindow::default(),
            scrolled_to_end: scroll.select(|view| {
                view.offset >= (view.content.height - view.viewport.height).max(Dp::ZERO)
            }),
            uniform: Uniform::new(&scroll, placement.clone()),
            measured: Measured::new(&scroll),
            pending_reveal: State::new(None),
            placement,
            scroll,
        }
    }
}

impl<K: 'static> LazyList<K> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn stats(&self) -> LazyListStats {
        self.pool.stats()
    }

    pub fn reveal(&self, index: usize) {
        self.pending_reveal.set(Some(index));
    }

    fn has_viewport(&self) -> bool {
        self.scroll.viewport() != Size::ZERO
    }

    fn take_reveal(&self, count: usize, laid_out: impl FnOnce() -> bool) -> Option<usize> {
        let settled = (self.pending_reveal.peek()).filter(|index| *index >= count || laid_out());
        if settled.is_some() {
            self.pending_reveal.set(None);
        }
        self.pending_reveal.track();
        settled.filter(|index| *index < count)
    }

    pub fn jump_to_end(&self) {
        match self.placement.peek() {
            Some(Placement::Measured) => self.jump_to_measured_end(),
            Some(Placement::Uniform(_)) | None => self.scroll.jump_to(Dp::MAX),
        }
    }

    #[must_use]
    pub fn at_end(&self) -> bool {
        match self.placement.get() {
            Some(Placement::Measured) => self.measured.at_end.get(),
            Some(Placement::Uniform(_)) | None => self.scrolled_to_end.get(),
        }
    }
}

impl<K: Clone + Eq + Hash + 'static> LazyList<K> {
    pub(crate) fn compose(
        &self,
        ui: &mut Ui,
        layout: LazyLayout,
        items: &LazyItems<'_, K>,
        modifier: Modifier,
        bind: impl FnMut(&mut Ui, LazyItem<K>),
    ) {
        let viewport = ui.viewport();
        let pixel = viewport.pixel();
        let LazyLayout { sizing, gap } = layout;
        let window = match sizing {
            ItemSizing::Measured => self.place_measured(items, gap.get(), viewport),
            ItemSizing::Uniform { height, min_width } => {
                let cells = Cells {
                    height,
                    min_width,
                    gap,
                };
                self.place_uniform(items, cells, pixel)
            }
        };
        match window {
            Ok(window) => self.compose_window(ui, items.kind, window, modifier, bind),
            Err(error) => ui.fail(error),
        }
    }

    fn compose_window(
        &self,
        ui: &mut Ui,
        kind: ContentKind,
        window: Window<K>,
        modifier: Modifier,
        mut bind: impl FnMut(&mut Ui, LazyItem<K>),
    ) {
        let Window {
            count,
            columns,
            extent,
            items,
            arrangement,
            content,
        } = window;
        let container = kind.container(self, count, columns);
        ui.scroll(self.scroll.clone(), container.then(modifier), |ui| {
            let content = (Modifier::new().fill_max_width().min_size(Dp::ZERO, extent))
                .semantics(Semantics {
                    mode: SemanticsMode::Decorative,
                    ..Semantics::default()
                })
                .then(content);
            ui.layout(arrangement, content, |ui| {
                for PlacedItem { item, frame } in items {
                    let (row, column) = (item.index / columns, item.index % columns);
                    let placed = kind.item(row, column).then(frame);
                    ui.key(item.key.clone(), placed, |ui| bind(ui, item));
                }
            });
        });
    }
}
