// SPDX-License-Identifier: GPL-3.0-only
use super::Inherited;
use super::scroll::Scrolled;
use crate::geometry::{Axis, Point, Rect};
use crate::scene::Transform;
use crate::units::Dp;
use crate::view::output::GroupId;
use crate::view::sweep::Sweep;
use crate::view::{TextMeasurer, View};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::view) enum Culling {
    #[default]
    Off,
    Outside(Rect),
    Everything,
}

impl Culling {
    pub fn in_frame(self, transform: Transform) -> Self {
        match self {
            Self::Outside(shown) => Self::Outside(transform.inverse().rect(shown)),
            Self::Off | Self::Everything => self,
        }
    }

    pub fn while_still(self, still: bool) -> Self {
        if still { self } else { Self::Off }
    }

    pub fn shown_from(self, transform: Transform) -> Self {
        match self {
            Self::Outside(local) => Self::Outside(transform.rect(local)),
            Self::Off | Self::Everything => self,
        }
    }

    pub fn culls(self, extent: Rect) -> bool {
        match self {
            Self::Off => false,
            Self::Outside(window) => extent.intersection(window).is_none(),
            Self::Everything => true,
        }
    }

    pub fn covers(self, needed: Self) -> bool {
        match (self, needed) {
            (Self::Off, _) | (_, Self::Everything) => true,
            (Self::Outside(painted), Self::Outside(needed)) => encloses(painted, needed),
            (Self::Outside(_) | Self::Everything, Self::Off)
            | (Self::Everything, Self::Outside(_)) => false,
        }
    }

    fn visible_part(self, viewport: Rect) -> Option<Rect> {
        match self {
            Self::Off => Some(viewport),
            Self::Outside(window) => viewport.intersection(window),
            Self::Everything => None,
        }
    }
}

fn encloses(outer: Rect, inner: Rect) -> bool {
    let (end, inner_end) = (outer.bottom_right(), inner.bottom_right());
    outer.x <= inner.x && outer.y <= inner.y && inner_end.x <= end.x && inner_end.y <= end.y
}

pub(super) struct ScrollCulling {
    pub content: Culling,
    pub window: Option<Rect>,
    pub covers: Option<Sweep>,
}

pub(super) struct ScrolledView {
    pub viewport: Rect,
    pub around: Culling,
    pub axis: Axis,
    pub sweep: Option<Sweep>,
    pub painted_before: Option<Rect>,
}

impl ScrolledView {
    pub fn culling(self) -> ScrollCulling {
        let Some(sweep) = self.sweep else {
            return ScrollCulling {
                content: Culling::Off,
                window: None,
                covers: None,
            };
        };
        let Some(visible) = self.around.visible_part(self.viewport) else {
            return ScrollCulling {
                content: Culling::Everything,
                window: None,
                covers: None,
            };
        };
        let axis = self.axis;
        let needed = along(
            axis,
            visible,
            axis.start(visible) - sweep.high,
            axis.end(visible) - sweep.low,
        );
        let reach = axis.length(self.viewport.size());
        let fresh = along(
            axis,
            needed,
            axis.start(needed) - reach,
            axis.end(needed) + reach,
        );
        let window = (self.painted_before)
            .filter(|painted| encloses(*painted, needed))
            .and_then(|painted| painted.intersection(fresh))
            .unwrap_or(fresh);
        ScrollCulling {
            content: Culling::Outside(window),
            window: Some(window),
            covers: Some(Sweep {
                low: axis.end(visible) - axis.end(window),
                high: axis.start(visible) - axis.start(window),
            }),
        }
    }
}

fn along(axis: Axis, cross: Rect, start: Dp, end: Dp) -> Rect {
    let length = (end - start).max(Dp::ZERO);
    match axis {
        Axis::Horizontal => Rect::new(start, cross.y, length, cross.height),
        Axis::Vertical => Rect::new(cross.x, start, cross.width, length),
    }
}

impl View {
    pub(super) fn scroll_culling(
        &mut self,
        index: usize,
        scrolled: &Scrolled,
        viewport: Rect,
        start: Point,
        inside: &Inherited,
        transform: Transform,
    ) -> ScrollCulling {
        let id = self.nodes[index].id;
        let culling = ScrolledView {
            viewport,
            around: inside.culling.in_frame(transform),
            axis: scrolled.axis(),
            sweep: scrolled.sweep(),
            painted_before: (self.painting.scroll_windows.get(&id))
                .map(|window| window.translated(start)),
        }
        .culling();
        let windows = &mut self.painting.scroll_windows;
        match culling.window {
            Some(window) => {
                let relative = window.translated(Point::new(-start.x, -start.y));
                let _window_of_the_previous_paint = windows.insert(id, relative);
            }
            None => {
                let _window_of_the_previous_paint = windows.remove(&id);
            }
        }
        culling
    }

    pub(super) fn paint_scrolled_children(
        &mut self,
        index: usize,
        start: Point,
        inner: Transform,
        inherited: Inherited,
        covers: Option<Sweep>,
        text: &mut impl TextMeasurer,
    ) {
        let group = GroupId::Content(self.nodes[index].id);
        let outside = std::mem::take(&mut self.painting.culled);
        let depth = self.painting.scroll_cullings.len();
        self.painting.scroll_cullings.push((group, covers));
        self.paint_children(index, start, inner, inherited, text);
        self.painting.scroll_cullings.truncate(depth);
        let culled = std::mem::replace(&mut self.painting.culled, outside);
        self.painting.culled |= culled;
        if culled && let Some(covers) = covers {
            self.followers.record_culling(group, covers);
        }
    }
}
