// SPDX-License-Identifier: GPL-3.0-only
use super::culling::Culling;
use super::scale;
use crate::effects::blur_reach;
use crate::geometry::{Point, Rect};
use crate::output::finest_step;
use crate::reactive::{Phase, untracked};
use crate::scene::Transform;
use crate::scroll::ScrollState;
use crate::ui::{FieldContent, Identity, ModifierElement, NodeKind};
use crate::units::Dp;
use crate::view::layout::shown_children;
use crate::view::{HitClip, View, accessibility};
use lavashell_enum_values::FlagSet;

pub(super) struct Offscreen(Vec<Placed>);

struct Placed {
    index: usize,
    rect: Rect,
    content: Rect,
}

enum Reach {
    Paints,
    Spans(Rect),
}

impl View {
    pub(super) fn offscreen(
        &self,
        index: usize,
        pos: Point,
        origin: Point,
        culling: Culling,
    ) -> Option<Offscreen> {
        if culling == Culling::Off {
            return None;
        }
        let mut placed = Vec::new();
        match self.reach(index, pos, origin, &mut placed) {
            Reach::Spans(extent) if culling.culls(extent) => Some(Offscreen(placed)),
            Reach::Spans(_) | Reach::Paints => None,
        }
    }

    pub(super) fn place_offscreen(
        &mut self,
        offscreen: Offscreen,
        transform: Transform,
        clips: &[HitClip],
    ) {
        for Placed {
            index,
            rect,
            content,
        } in offscreen.0
        {
            let bounds = transform.rect(rect);
            self.layout[index].rect = bounds;
            self.layout[index].painted_group = self.routing.moving.current_follower;
            let group = self.routing.moving.current;
            let defer_clips = self
                .routing
                .moving
                .defers_clips(group, self.accessibility.text_geometry);
            let geometry = accessibility::SemanticGeometry::new(
                bounds,
                transform.rect(content),
                transform.scale,
                clips,
                group,
                defer_clips,
            );
            let node = &self.nodes[index];
            let _geometry_of_the_previous_frame =
                self.accessibility.geometry.insert(node.id, geometry);
            if let Some(component) = &node.component
                && component.scope.dirty().contains(Phase::Paint)
            {
                component.scope.forget(Phase::Paint);
                self.retained.forget_painting(node.id);
            }
        }
        self.painting.culled = true;
    }

    fn reach(&self, index: usize, pos: Point, origin: Point, placed: &mut Vec<Placed>) -> Reach {
        let (Some(moved), Some(shift)) = (self.resting_offset(index), self.resting_shift(index))
        else {
            return Reach::Paints;
        };
        let layout = &self.layout[index];
        let at = pos.offset(moved.x, moved.y);
        let rect = Rect::new(
            at.x + layout.offset.x,
            at.y + layout.offset.y,
            layout.size.width,
            layout.size.height,
        );
        let laid_out = rect.translated(Point::new(-origin.x, -origin.y));
        let Some(overflow) = self
            .overflow(index)
            .filter(|_| !self.paints_anyway(index, laid_out))
        else {
            return Reach::Paints;
        };
        let start = at.offset(layout.content_start().x, layout.content_start().y);
        let content = Rect::from_size(layout.innermost_layer()).translated(start);
        placed.push(Placed {
            index,
            rect,
            content,
        });
        let inner = start.offset(shift.x, shift.y);
        let mut extent = rect.outset(overflow);
        for (position, child) in shown_children(&self.nodes, &self.layout, index) {
            let offset = layout.children[position];
            let child_pos = inner.offset(offset.x, offset.y);
            match self.reach(child, child_pos, inner, placed) {
                Reach::Paints => return Reach::Paints,
                Reach::Spans(child_extent) => extent = extent.union(child_extent),
            }
        }
        Reach::Spans(extent.outset(self.content_overflow(index)))
    }

    fn paints_anyway(&self, index: usize, laid_out: Rect) -> bool {
        let node = &self.nodes[index];
        matches!(node.identity, Identity::Shared { .. })
            || node.modal
            || scale::about(laid_out, node.visual_scale.get()).is_some()
            || self.is_rotated(index)
            || self.crossings.crossed(index).is_some()
            || self.routing.focus.node() == Some(node.id)
            || !self.rests_at(index, laid_out)
            || self.painting.hover_effects.show_on(node.id)
            || self.shaped_text_is_stale(index)
    }

    fn is_rotated(&self, index: usize) -> bool {
        (self.nodes[index].modifier.iter()).any(|element| match element {
            ModifierElement::Rotation(angle) => !angle.get().is_full_turn(),
            ModifierElement::AnimatedRotation(angle) => {
                angle.is_running() || !angle.peek().is_full_turn()
            }
            _ => false,
        })
    }

    fn resting_offset(&self, index: usize) -> Option<Point> {
        (self.nodes[index].modifier.iter()).try_fold(Point::default(), |moved, element| {
            match element {
                ModifierElement::AnimatedOffset(animation) if !animation.is_running() => {
                    let at = animation.peek();
                    Some(moved.offset(at.x, at.y))
                }
                ModifierElement::AnimatedOffset(_) | ModifierElement::FollowScroll { .. } => None,
                _ => Some(moved),
            }
        })
    }

    fn resting_shift(&self, index: usize) -> Option<Point> {
        let moving = (self.scroll_state(index))
            .and_then(ScrollState::moving_animation)
            .is_some_and(|animation| animation.is_running());
        (!moving).then(|| {
            untracked(|| (self.scrolls).content_shift(&self.nodes[index], &self.layout[index]))
        })
    }

    fn overflow(&self, index: usize) -> Option<Dp> {
        let node = &self.nodes[index];
        let step = finest_step();
        if matches!(node.kind, NodeKind::Canvas { .. }) {
            return None;
        }
        let interaction = self.still_interaction_reach(index, step)?;
        let modifiers = node.modifier.iter().map(|element| match element {
            ModifierElement::Shadow { shadow, .. } if !shadow.inset => shadow.reach(step),
            ModifierElement::Outline { stroke, offset, .. } => *offset + stroke.reach(),
            ModifierElement::Border { stroke, .. } => stroke.reach(),
            ModifierElement::Material(shaped) => shaped.material.reach(step),
            _ => Dp::ZERO,
        });
        Some(modifiers.fold(interaction, Dp::max))
    }

    fn content_overflow(&self, index: usize) -> Dp {
        let step = finest_step();
        (self.nodes[index].modifier.iter())
            .map(|element| match element {
                ModifierElement::Effect { blur, filter } => {
                    let filtered = filter
                        .as_ref()
                        .map_or(Dp::ZERO, |filter| filter.outset.get());
                    blur.get() * blur_reach(step) + filtered
                }
                ModifierElement::MaterialGroup { material, spacing } => {
                    spacing.get() + material.reach(step)
                }
                _ => Dp::ZERO,
            })
            .fold(Dp::ZERO, |total, reach| total + reach)
    }

    fn shaped_text_is_stale(&self, index: usize) -> bool {
        let node = &self.nodes[index];
        let value = match &node.kind {
            NodeKind::Text(value, _)
                if self.accessibility.text_geometry || self.text_selectable(index) =>
            {
                value
            }
            NodeKind::TextInput {
                content: FieldContent::Plain { value, .. },
                ..
            } => value,
            _ => return false,
        };
        (self.editing.positions.get(&node.id)).is_none_or(|shaped| shaped.value != *value)
    }
}
