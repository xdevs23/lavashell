// SPDX-License-Identifier: GPL-3.0-only
use super::{
    DynamicPaintKey, InteractionKey, PaintingPlace, PointerKey, SubtreeCacheData, SubtreeLayoutKey,
    SubtreePaintPlan,
};
use crate::ui::NodeId;
use crate::view::View;
use crate::view::component::collect_descendants_vec;
use crate::view::layout::Visibility;
use crate::view::paint::{self, Culling, Inherited, Presented};

impl View {
    pub(super) fn plan_component_paint(
        &mut self,
        index: usize,
        id: NodeId,
        presented: &Presented,
        inherited: &Inherited,
        culling: Culling,
        place: &PaintingPlace,
    ) -> SubtreePaintPlan {
        let fast_matches = self.can_reuse_painting_fast(id, presented, inherited, culling);
        if fast_matches && let Some(reprojected) = self.reproject_painting(id, place) {
            return SubtreePaintPlan::Reuse(reprojected);
        }
        let current_subtree = self.tree_index.revision().is_some_and(|revision| {
            let composition = self.composition_revision();
            self.retained.paintings.get(&id).is_some_and(|painting| {
                painting.tree_revision == Some(revision)
                    && painting.composition_revision == composition
                    && painting.layout_revision == self.stats.layouts
            })
        });
        if current_subtree && let Some(old) = self.retained.paintings.get(&id) {
            let subtree_dirty = old
                .component_descendants
                .iter()
                .any(|&i| self.nodes[i].component_is_dirty());
            let indices: Vec<usize> = old.geometry.iter().map(|entry| entry.index).collect();
            let dynamic =
                self.dynamic_paint_key(index, &indices, &old.descendant_ids, presented, inherited);
            if !fast_matches && !subtree_dirty {
                let editing = (dynamic.interaction.focused)
                    .is_some_and(|focused| self.editing.edits.contains_key(&focused.node));
                let current = old.key.dynamic == dynamic
                    && (old.culled_outside).is_none_or(|painted| painted.covers(culling));
                if !editing
                    && current
                    && let Some(reprojected) = self.reproject_painting(id, place)
                {
                    return SubtreePaintPlan::Reuse(reprojected);
                }
            }
            if let Some(old) = self.retained.paintings.remove(&id) {
                return SubtreePaintPlan::Repaint {
                    subtree: SubtreeCacheData {
                        indices,
                        descendant_ids: old.descendant_ids,
                        component_descendants: old.component_descendants,
                        layout: old.key.layout,
                    },
                    dynamic: Box::new(dynamic),
                };
            }
        }
        let mut indices = Vec::new();
        collect_descendants_vec(&self.nodes, index, &mut indices);
        indices.sort_unstable();
        let mut descendant_ids: Vec<NodeId> = indices.iter().map(|&i| self.nodes[i].id).collect();
        descendant_ids.sort_unstable();
        let layout = self.subtree_layout_key(&indices);
        let dynamic =
            self.dynamic_paint_key(index, &indices, &descendant_ids, presented, inherited);
        let component_descendants: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&i| self.nodes[i].component.is_some())
            .collect();
        if !fast_matches {
            let editing = (dynamic.interaction.focused)
                .is_some_and(|focused| self.editing.edits.contains_key(&focused.node));
            let subtree_dirty = component_descendants
                .iter()
                .any(|&i| self.nodes[i].component_is_dirty());
            if !editing
                && !subtree_dirty
                && (self.retained.paintings.get(&id)).is_some_and(|painting| {
                    painting.key.dynamic == dynamic
                        && painting.key.layout == layout
                        && (painting.culled_outside).is_none_or(|painted| painted.covers(culling))
                })
                && let Some(reprojected) = self.reproject_painting(id, place)
            {
                return SubtreePaintPlan::Reuse(reprojected);
            }
        }
        SubtreePaintPlan::Repaint {
            subtree: SubtreeCacheData {
                indices,
                descendant_ids,
                component_descendants,
                layout,
            },
            dynamic: Box::new(dynamic),
        }
    }

    fn subtree_layout_key(&self, indices: &[usize]) -> SubtreeLayoutKey {
        let mut sizes = Vec::with_capacity(indices.len());
        let mut hidden = Vec::new();
        let mut selectable = Vec::new();
        let start_count: usize = indices.iter().map(|&i| self.layout[i].starts.len()).sum();
        let mut starts = Vec::with_capacity(start_count);
        for &i in indices {
            let id = self.nodes[i].id;
            let layout = &self.layout[i];
            sizes.push((id, layout.size));
            if layout.visibility == Visibility::Hidden {
                hidden.push(id);
            }
            if self.text_selectable(i) {
                selectable.push(id);
            }
            starts.extend(layout.starts.iter().map(|&start| (id, start)));
        }
        SubtreeLayoutKey {
            sizes,
            hidden,
            selectable,
            starts,
        }
    }

    fn dynamic_paint_key(
        &self,
        root: usize,
        indices: &[usize],
        sorted_ids: &[NodeId],
        presented: &Presented,
        inherited: &Inherited,
    ) -> DynamicPaintKey {
        let contains_id = |id: NodeId| sorted_ids.binary_search(&id).is_ok();
        let local = |id: Option<NodeId>| id.filter(|&id| contains_id(id));
        let focused =
            (self.routing.focus.focused_node()).filter(|focused| contains_id(focused.node));
        let pointers = if self.routing.pointers.is_empty() {
            Vec::new()
        } else {
            (self.routing.pointers.values())
                .map(|pointer| PointerKey {
                    capture: local(pointer.capture()),
                    over: local(pointer.over()),
                    hover_target: local(pointer.hover_target()),
                })
                .filter(|pointer| *pointer != PointerKey::default())
                .collect()
        };
        let leaving = if self.transitions.has_departures() {
            self.painting
                .sibling_orders
                .leaving_under(sorted_ids.iter().copied(), |id| {
                    self.transitions.is_leaving(id)
                })
        } else {
            Vec::new()
        };
        let crossed = if self.crossings.is_empty() {
            Vec::new()
        } else {
            (indices.iter())
                .filter(|i| **i != root)
                .filter_map(|i| Some((self.nodes[*i].id, self.crossings.crossed(*i)?.clone())))
                .collect()
        };
        let shown_grafts = if self.tree_index.grafts().is_empty() {
            Vec::new()
        } else {
            (indices.iter())
                .filter_map(|i| {
                    let node = &self.nodes[*i];
                    let namespace = paint::graft::grafted_namespace(node)?;
                    Some((
                        node.id,
                        self.painting.graft_showing.shows(namespace, node.id),
                    ))
                })
                .collect()
        };
        DynamicPaintKey {
            look: presented.look(),
            interaction: InteractionKey {
                focused,
                focus_source: focused.and(self.routing.focus.source()),
                pointers,
                window_focused: self.window_focused,
                modal_root: self.routing.modal_root,
            },
            leaving,
            crossed,
            content_colors: inherited.content_colors.clone(),
            source: inherited.source,
            shown_grafts,
        }
    }

    fn can_reuse_painting_fast(
        &self,
        id: NodeId,
        presented: &Presented,
        inherited: &Inherited,
        culling: Culling,
    ) -> bool {
        let Some(revision) = self.tree_index.revision() else {
            return false;
        };
        let Some(painting) = self.retained.paintings.get(&id) else {
            return false;
        };
        if painting.tree_revision != Some(revision)
            || painting.layout_revision != self.stats.layouts
            || painting.key.dynamic.source != inherited.source
            || painting.key.dynamic.content_colors != *inherited.content_colors
            || painting.key.dynamic.look != presented.look()
            || painting
                .culled_outside
                .is_some_and(|painted| !painted.covers(culling))
        {
            return false;
        }
        if !self.crossings.is_empty()
            || self.transitions.has_departures()
            || !self.tree_index.grafts().is_empty()
            || !painting.key.dynamic.crossed.is_empty()
            || !painting.key.dynamic.leaving.is_empty()
            || !painting.key.dynamic.shown_grafts.is_empty()
        {
            return false;
        }
        if painting.key.dynamic.interaction.window_focused != self.window_focused
            || painting.key.dynamic.interaction.modal_root != self.routing.modal_root
        {
            return false;
        }
        let focused = (self.routing.focus.focused_node())
            .filter(|focused| painting.contains_descendant(focused.node));
        if focused != painting.key.dynamic.interaction.focused
            || focused.and(self.routing.focus.source())
                != painting.key.dynamic.interaction.focus_source
            || focused.is_some_and(|focused| self.editing.edits.contains_key(&focused.node))
        {
            return false;
        }
        if self.routing.pointers.is_empty() {
            if !painting.key.dynamic.interaction.pointers.is_empty() {
                return false;
            }
        } else {
            let local = |node: Option<NodeId>| node.filter(|&id| painting.contains_descendant(id));
            let pointers = (self.routing.pointers.values())
                .map(|pointer| PointerKey {
                    capture: local(pointer.capture()),
                    over: local(pointer.over()),
                    hover_target: local(pointer.hover_target()),
                })
                .filter(|pointer| *pointer != PointerKey::default());
            if !pointers.eq(painting.key.dynamic.interaction.pointers.iter().copied()) {
                return false;
            }
        }
        !painting
            .component_descendants
            .iter()
            .any(|&i| self.nodes[i].component_is_dirty())
    }
}
