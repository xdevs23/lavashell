// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::FlagSet;
use lavashell_core::geometry::{Rect, Size};
use lavashell_core::units::Dp;
use lavashell_core::window::{Edges, WindowState};

#[derive(Clone, Copy, Debug, Default)]
struct WindowMargin(Size);

impl WindowMargin {
    fn around(window: Rect, surface: Size) -> Self {
        Self(Size::new(
            surface.width - window.width,
            surface.height - window.height,
        ))
    }

    fn surface_around(self, window: Size) -> Size {
        Size::new(window.width + self.0.width, window.height + self.0.height)
    }

    fn matches(self, other: Self, pixel: Dp) -> bool {
        let within_half_a_pixel = |length: Dp, other: Dp| (length - other).abs() < pixel / 2.0;
        within_half_a_pixel(self.0.width, other.0.width)
            && within_half_a_pixel(self.0.height, other.0.height)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum WindowFit {
    Fits(Rect),
    Resized,
}

#[derive(Clone, Copy, Debug)]
enum Attempt {
    Settled,
    Trying,
    Reverted,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct SurfaceSizing {
    window: Size,
    margin: WindowMargin,
    refused: Option<WindowMargin>,
    attempt: Attempt,
    free_edges: Edges,
}

impl SurfaceSizing {
    pub(super) fn new(window: Size) -> Self {
        Self {
            window,
            margin: WindowMargin::default(),
            refused: None,
            attempt: Attempt::Settled,
            free_edges: Edges::all(),
        }
    }

    pub(super) fn surface(&self) -> Size {
        self.margin.surface_around(self.window)
    }

    pub(super) fn configure(
        &mut self,
        width: Option<Dp>,
        height: Option<Dp>,
        window: Option<WindowState>,
    ) {
        self.window = Size::new(
            width.unwrap_or(self.window.width),
            height.unwrap_or(self.window.height),
        );
        if let Some(state) = window {
            self.free_edges = state.free_edges();
        }
        if self.free_edges.is_empty() {
            self.margin = WindowMargin::default();
        }
        self.refused = None;
        self.attempt = Attempt::Settled;
    }

    pub(super) fn fit(&mut self, bounds: Rect, pixel: Dp) -> WindowFit {
        let proposed = WindowMargin::around(bounds, self.surface());
        let (attempt, fit) = match self.attempt {
            Attempt::Settled if self.tries(proposed, pixel) => {
                self.margin = proposed;
                (Attempt::Trying, WindowFit::Resized)
            }
            Attempt::Trying if !proposed.matches(self.margin, pixel) => {
                self.refused = Some(self.margin);
                self.margin = WindowMargin::default();
                (Attempt::Reverted, WindowFit::Resized)
            }
            Attempt::Settled | Attempt::Trying | Attempt::Reverted => {
                (Attempt::Settled, WindowFit::Fits(bounds))
            }
        };
        self.attempt = attempt;
        fit
    }

    fn tries(&self, proposed: WindowMargin, pixel: Dp) -> bool {
        let refused = (self.refused).is_some_and(|refused| proposed.matches(refused, pixel));
        !self.free_edges.is_empty() && !refused && !proposed.matches(self.margin, pixel)
    }
}
