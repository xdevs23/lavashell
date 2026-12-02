// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::geometry::{Rect, Size};
use lavashell_core::scene::tree::Presented;
use lavashell_core::surface::{SurfaceChange, SurfaceId, SurfaceState};
use lavashell_draw::PathData;
use lavashell_error_chain::message_chain;
use lavashell_renderer::backdrop_cells;
use std::borrow::Cow;
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct BackdropBlurs {
    surfaces: BTreeMap<SurfaceId, BackdropBlur>,
}

struct BackdropBlur {
    window_outline: Option<PathData>,
    presented: Option<Vec<Rect>>,
}

impl BackdropBlurs {
    pub(crate) fn blur_within(&mut self, surface: SurfaceId, window_outline: Option<PathData>) {
        let presented = (self.surfaces.remove(&surface)).and_then(|blur| blur.presented);
        let blur = BackdropBlur {
            window_outline,
            presented,
        };
        let _replaced_blur = self.surfaces.insert(surface, blur);
    }

    pub(crate) fn forget(&mut self, surface: SurfaceId) {
        let _forgotten_blur = self.surfaces.remove(&surface);
    }

    pub(crate) fn blur_frame<'s>(
        &self,
        surface: SurfaceId,
        state: &'s SurfaceState,
        scene: Presented<'_>,
        size: Size,
    ) -> FrameBlur<'s> {
        let Some(blur) = self.surfaces.get(&surface) else {
            return FrameBlur {
                surface,
                state: Cow::Borrowed(state),
                found_cells: None,
            };
        };
        let found_cells = (backdrop_cells(scene, size, blur.window_outline.as_ref()))
            .inspect_err(|error| {
                log::warn!(
                    "the blur region of surface {} keeps the cells of its last shown frame: {}",
                    surface.get(),
                    message_chain(error)
                );
            })
            .ok();
        let cells = found_cells.as_deref().or(blur.presented.as_deref());
        FrameBlur {
            surface,
            state: with_blur_cells(state, cells),
            found_cells,
        }
    }

    pub(crate) fn mark_shown(&mut self, frame: FrameBlur<'_>) {
        if let (Some(blur), Some(cells)) =
            (self.surfaces.get_mut(&frame.surface), frame.found_cells)
        {
            blur.presented = Some(cells);
        }
    }

    pub(crate) fn committed_state<'s>(
        &self,
        surface: SurfaceId,
        state: &'s SurfaceState,
    ) -> Cow<'s, SurfaceState> {
        (self.surfaces.get(&surface)).map_or(Cow::Borrowed(state), |blur| {
            with_blur_cells(state, blur.presented.as_deref())
        })
    }
}

pub(crate) struct FrameBlur<'s> {
    surface: SurfaceId,
    pub(crate) state: Cow<'s, SurfaceState>,
    found_cells: Option<Vec<Rect>>,
}

fn with_blur_cells<'s>(state: &'s SurfaceState, cells: Option<&[Rect]>) -> Cow<'s, SurfaceState> {
    let Some(cells) = cells else {
        return Cow::Borrowed(state);
    };
    let mut blurred = state.clone();
    blurred.apply(SurfaceChange::BlurRegion(Some(cells.to_vec())));
    Cow::Owned(blurred)
}

#[cfg(test)]
mod tests;
