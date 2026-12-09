// SPDX-License-Identifier: GPL-3.0-only
use super::GuestDetached;
use super::arrival::ArrivedScene;
use super::surfaces::HostedSurfaces;
use lavashell_actor::Closed;
use lavashell_core::geometry::{FinitePoint, Rect, Size};
use lavashell_core::image::{ImageFit, StreamImage};
use lavashell_core::scene::tree::{
    ApplyError, Change, Content, Packet, RebuildError, SceneNodeId, SceneTree, StreamLeaf,
};
use lavashell_core::scene::{ChangeSink, SinkId};
use lavashell_core::units::{Density, Dp};
use lavashell_hosting_protocol::{SceneElement, SceneRevision, SurfaceId, UpdateBase};
use std::collections::BTreeMap;
use std::mem;
use std::sync::Arc;

#[cfg(test)]
mod tests;

#[derive(Clone)]
struct PlacedSurface {
    surface: SurfaceId,
    origin: FinitePoint,
}

#[derive(Default)]
pub(super) struct MirroredScene {
    tree: SceneTree,
    revision: Option<SceneRevision>,
    shown: Shown,
    placements: BTreeMap<SceneNodeId, PlacedSurface>,
    density: Option<Density>,
}

#[derive(Default)]
enum Shown {
    #[default]
    Nowhere,
    In {
        shown_to: SinkId,
        unshown: Vec<Change>,
    },
}

#[derive(Debug)]
pub(super) enum MirrorFrameError {
    Sink(Closed),
    Rebuild(RebuildError),
}

impl MirroredScene {
    pub(super) fn apply(
        &mut self,
        arrived: ArrivedScene,
        surfaces: &HostedSurfaces,
    ) -> Result<SceneRevision, GuestDetached> {
        if let UpdateBase::Empty = arrived.base {
            self.tree = SceneTree::default();
            self.shown = Shown::Nowhere;
            self.placements.clear();
        }
        for element in arrived.elements {
            let (change, removed_subtree) = match element {
                SceneElement::Change(change) => {
                    let removed = match &change {
                        Change::Insert { id, .. } | Change::SetContent { id, .. } => {
                            self.placements.retain(|&leaf, _| leaf != *id);
                            false
                        }
                        Change::Remove { .. } => true,
                        Change::Move { .. } | Change::SetSlot { .. } => false,
                    };
                    (change, removed)
                }
                SceneElement::ShowSurface(placement) => {
                    if !surfaces.contains(placement.surface) {
                        return Err(GuestDetached::UnknownSurface(placement.surface));
                    }
                    let content = surface_content(
                        surfaces.image(placement.surface),
                        placement.origin,
                        self.density,
                    )
                    .map_err(GuestDetached::Scene)?;
                    let change = Change::SetContent {
                        id: placement.leaf,
                        content,
                    };
                    (self.tree)
                        .apply_change(SceneTree::ROOT, change.clone())
                        .map_err(GuestDetached::Scene)?;
                    if let Some(previous) = self.placements.insert(
                        placement.leaf,
                        PlacedSurface {
                            surface: placement.surface,
                            origin: placement.origin,
                        },
                    ) && previous.surface != placement.surface
                    {
                        log::debug!(
                            "replaced surface {:?} with {:?} on leaf {}",
                            previous.surface,
                            placement.surface,
                            placement.leaf
                        );
                    }
                    if let Shown::In { unshown, .. } = &mut self.shown {
                        unshown.push(change);
                    }
                    continue;
                }
            };
            (self.tree)
                .apply_change(SceneTree::ROOT, change.clone())
                .map_err(GuestDetached::Scene)?;
            if removed_subtree {
                self.placements
                    .retain(|&leaf, _| self.tree.contains(SceneTree::ROOT, leaf));
            }
            if let Shown::In { unshown, .. } = &mut self.shown {
                unshown.push(change);
            }
        }
        self.revision = Some(arrived.revision);
        Ok(arrived.revision)
    }

    pub(super) fn shows_surface(&self, surface: SurfaceId) -> bool {
        self.placements
            .values()
            .any(|placement| placement.surface == surface)
    }

    pub(super) fn update_surface(&mut self, surface: SurfaceId, image: &StreamImage) {
        let affected: Vec<(SceneNodeId, FinitePoint)> = self
            .placements
            .iter()
            .filter(|(_, placement)| placement.surface == surface)
            .map(|(&leaf, placement)| (leaf, placement.origin))
            .collect();
        for (leaf, origin) in affected {
            match surface_content(Some(image), origin, self.density) {
                Ok(content) => self.apply_placement_content(leaf, content),
                Err(error) => log::error!(
                    "cannot build stream content for hosted surface {surface:?} on leaf {leaf}: {error}"
                ),
            }
        }
    }

    pub(super) fn clear_surface(&mut self, surface: SurfaceId) {
        let affected: Vec<SceneNodeId> = self
            .placements
            .iter()
            .filter(|(_, placement)| placement.surface == surface)
            .map(|(&leaf, _)| leaf)
            .collect();
        self.placements
            .retain(|_, placement| placement.surface != surface);
        for leaf in affected {
            match empty_packet_content() {
                Ok(content) => self.apply_placement_content(leaf, content),
                Err(error) => log::error!(
                    "cannot build empty packet while clearing surface {surface:?} on leaf {leaf}: {error}"
                ),
            }
        }
    }

    pub(super) fn set_density(&mut self, density: Density, surfaces: &HostedSurfaces) {
        if self.density == Some(density) {
            return;
        }
        self.density = Some(density);
        let placements: Vec<(SceneNodeId, PlacedSurface)> = self
            .placements
            .iter()
            .map(|(&leaf, placement)| (leaf, placement.clone()))
            .collect();
        for (leaf, placement) in placements {
            match surface_content(
                surfaces.image(placement.surface),
                placement.origin,
                self.density,
            ) {
                Ok(content) => self.apply_placement_content(leaf, content),
                Err(error) => log::error!(
                    "cannot update density for hosted surface {:?} on leaf {leaf}: {error}",
                    placement.surface
                ),
            }
        }
    }

    fn apply_placement_content(&mut self, leaf: SceneNodeId, content: Content) {
        let change = Change::SetContent { id: leaf, content };
        match self.tree.apply_change(SceneTree::ROOT, change.clone()) {
            Ok(()) => {
                if let Shown::In { unshown, .. } = &mut self.shown {
                    unshown.push(change);
                }
            }
            Err(ApplyError::UnknownNode(_)) => {
                self.placements.retain(|&existing, _| existing != leaf);
            }
            Err(error) => {
                log::warn!("cannot update hosted surface leaf {leaf}: {error}");
                self.placements.retain(|&existing, _| existing != leaf);
            }
        }
    }

    pub(super) fn needs_frame(&self) -> bool {
        match &self.shown {
            Shown::Nowhere => self.revision.is_some(),
            Shown::In { unshown, .. } => !unshown.is_empty(),
        }
    }

    pub(super) fn frame_into(
        &mut self,
        sink: &mut dyn ChangeSink<Error = Closed>,
    ) -> Result<(), MirrorFrameError> {
        let id = sink.id();
        let (changes, restarted) = match &mut self.shown {
            Shown::In { shown_to, unshown } if *shown_to == id => (mem::take(unshown), false),
            Shown::In { .. } | Shown::Nowhere => {
                let rebuilding = (self.tree)
                    .rebuilding_changes(SceneTree::ROOT)
                    .map_err(MirrorFrameError::Rebuild)?;
                sink.restart().map_err(MirrorFrameError::Sink)?;
                (rebuilding, true)
            }
        };
        self.shown = Shown::In {
            shown_to: id,
            unshown: Vec::new(),
        };
        if changes.is_empty() && !restarted {
            return Ok(());
        }
        for change in changes {
            sink.change(change).map_err(MirrorFrameError::Sink)?;
        }
        sink.end_frame().map_err(MirrorFrameError::Sink)
    }
}

fn surface_content(
    image: Option<&StreamImage>,
    origin: FinitePoint,
    density: Option<Density>,
) -> Result<Content, ApplyError> {
    let (Some(image), Some(density)) = (image, density) else {
        return empty_packet_content();
    };
    let scale = density.get();
    let size = Size::new(
        Dp::new(f64::from(image.size.width) / scale),
        Dp::new(f64::from(image.size.height) / scale),
    );
    let destination = Rect::new(origin.x.get(), origin.y.get(), size.width, size.height);
    Ok(Content::Stream(StreamLeaf::fitted(
        image.clone(),
        destination,
        ImageFit::Stretch,
        size,
    )))
}

fn empty_packet_content() -> Result<Content, ApplyError> {
    Packet::new(Arc::from([]))
        .map(Content::Packet)
        .map_err(ApplyError::Packet)
}
