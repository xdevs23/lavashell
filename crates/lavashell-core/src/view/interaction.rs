// SPDX-License-Identifier: GPL-3.0-only
use super::focus::FocusSource;
use super::paint::PaintOutput;
use super::pointers::Pointer;
use super::window_menu_key::WindowMenuKey;
use super::{InputEvent, View, paint};
use crate::animation::{Animation, AnimationError, Motion};
use crate::geometry::{Point, Rect};
use crate::keyboard::Key;
use crate::scene::{DrawCommand, MaterialCommands, Transform};
use crate::shape::{RoundedRect, Shape};
use crate::style::{
    AnimatedAppearance, FocusState, HoverState, InteractionState, PointerState, StateStyles, Tint,
};
use crate::ui::{Activation, Node, NodeId, NodeKind, PointerId, ViewTag};
use crate::units::{Dp, ScaleFactor};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct StyledAppearance {
    styles: StateStyles,
    state: InteractionState,
    pub animation: Animation<AnimatedAppearance>,
}

fn node_interaction_styles(node: &Node, selectable: bool) -> Option<&StateStyles> {
    if let Some(styles) = &node.state_styles {
        return Some(styles);
    }
    let styles = node.interaction.states.as_ref()?;
    let interactive =
        node.handles_input() || matches!(node.kind, NodeKind::TextInput { .. }) || selectable;
    (interactive || node.selected.is_some()).then_some(styles)
}

fn styled_appearance(
    motion: &Motion,
    visuals: &mut BTreeMap<NodeId, StyledAppearance>,
    id: NodeId,
    state: InteractionState,
    styles: &StateStyles,
) -> Result<AnimatedAppearance, AnimationError> {
    if let Some(visual) = visuals.get(&id)
        && visual.state == state
        && visual.styles == *styles
    {
        return Ok(visual.animation.get());
    }
    let visual = match visuals.entry(id) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => {
            let state = InteractionState {
                selected: false,
                ..state
            };
            entry.insert(StyledAppearance {
                animation: motion.animation(styles.appearance(state))?,
                styles: styles.clone(),
                state,
            })
        }
    };
    if visual.state != state || visual.styles != *styles {
        (visual.animation).animate_to(styles.appearance(state), styles.motion)?;
        visual.state = state;
        visual.styles = styles.clone();
    }
    Ok(visual.animation.get())
}

impl View {
    pub fn cancel_pending_text_drag(&mut self) {
        self.cancel_text_drag();
    }

    #[must_use]
    pub fn interaction_state<T: ViewTag>(&self, tag: &T) -> Option<InteractionState> {
        let hovered_within = self.hovered_within_nodes();
        (self.index_tagged(tag)).map(|index| self.interaction_state_at(index, &hovered_within))
    }

    pub(super) fn hovered_within_nodes(&self) -> BTreeSet<NodeId> {
        let mut hovered_within = BTreeSet::new();
        self.collect_hovered_within(&mut hovered_within);
        hovered_within
    }

    pub(super) fn refresh_hovered_within(&mut self) {
        self.painting.hovered_within.clear();
        if self.routing.pointers.is_empty() {
            return;
        }
        let mut hovered_within = std::mem::take(&mut self.painting.hovered_within);
        self.collect_hovered_within(&mut hovered_within);
        self.painting.hovered_within = hovered_within;
    }

    fn collect_hovered_within(&self, target: &mut BTreeSet<NodeId>) {
        target.extend(
            (self.routing.pointers.values())
                .flat_map(Pointer::hovered)
                .filter_map(|hovered| self.tree_index.index_of(hovered))
                .flat_map(|hovered| self.parents.ancestry(hovered))
                .map(|index| self.nodes[index].id),
        );
    }

    fn interaction_state_at(
        &self,
        index: usize,
        hovered_within: &BTreeSet<NodeId>,
    ) -> InteractionState {
        let node = &self.nodes[index];
        let id = node.id;
        let disabled = self.input_disabled(index);
        let available = !disabled && self.window_focused;
        let focused = available && self.routing.focus.node() == Some(id);
        InteractionState {
            pointer: PointerState {
                hover: if disabled {
                    HoverState::Elsewhere
                } else {
                    self.hover_of(id, hovered_within)
                },
                active: !disabled
                    && (self.routing.is_pressed(id)
                        || focused && self.routing.focus.pressed_key().is_some()),
                captured: !disabled && self.routing.is_captured(id),
            },
            focus: FocusState {
                focused,
                visible: focused && self.focus_shows_on(index),
            },
            disabled,
            selected: node.selected == Some(true),
        }
    }

    fn hover_of(&self, id: NodeId, hovered_within: &BTreeSet<NodeId>) -> HoverState {
        if self.routing.is_hovered(id) {
            HoverState::OverNode
        } else if hovered_within.contains(&id) {
            HoverState::OverDescendant
        } else {
            HoverState::Elsewhere
        }
    }

    pub(super) fn interaction_visual(
        &mut self,
        index: usize,
        inherited: paint::Inherited,
    ) -> Option<AnimatedAppearance> {
        match inherited.source {
            paint::Source::Composition => {
                self.live_interaction_visual(index, inherited.composed_parent)
            }
            paint::Source::Leaving => {
                (self.painting.interaction_visuals.get(&self.nodes[index].id))
                    .map(|styled| styled.animation.get())
            }
        }
    }

    fn live_interaction_visual(
        &mut self,
        index: usize,
        composed_parent: usize,
    ) -> Option<AnimatedAppearance> {
        let id = self.nodes[index].id;
        let has_observer = self.nodes[index].interaction_observer.is_some();
        let selectable = self.text_selectable(index);
        let has_styles = node_interaction_styles(&self.nodes[index], selectable).is_some();
        if !has_observer && !has_styles {
            if !self.painting.interaction_visuals.is_empty() {
                let _visuals_of_a_node_without_styles =
                    self.painting.interaction_visuals.remove(&id);
            }
            return None;
        }
        let state = self.interaction_state_at(index, &self.painting.hovered_within);
        if let Some(observer) = &self.nodes[index].interaction_observer
            && observer.peek() != state
        {
            observer.set(state);
        }
        let Some(styles) = node_interaction_styles(&self.nodes[index], selectable) else {
            if !self.painting.interaction_visuals.is_empty() {
                let _visuals_of_a_node_without_styles =
                    self.painting.interaction_visuals.remove(&id);
            }
            return None;
        };
        match styled_appearance(
            &self.motion,
            &mut self.painting.interaction_visuals,
            id,
            state,
            styles,
        ) {
            Ok(appearance) => Some(appearance),
            Err(error) => {
                self.failures.fail_paint(composed_parent, error);
                None
            }
        }
    }

    pub(super) fn observes_interaction(&self, index: usize) -> bool {
        self.nodes[index].interaction_observer.is_some() || self.interaction_styles(index).is_some()
    }

    pub(super) fn focus_affects_paint(&self, index: usize) -> bool {
        self.observes_interaction(index)
            || matches!(self.nodes[index].kind, NodeKind::TextInput { .. })
            || self.focus_shows_on(index)
                && (self.nodes[index].interaction.focus.is_some()
                    || (self.parents.ancestry(index))
                        .any(|ancestor| self.nodes[ancestor].focus_within.is_some()))
    }

    fn interaction_styles(&self, index: usize) -> Option<&StateStyles> {
        node_interaction_styles(&self.nodes[index], self.text_selectable(index))
    }

    pub(super) fn still_interaction_reach(&self, index: usize, channel_step: f64) -> Option<Dp> {
        self.with_still_interaction(index, |look| match look {
            Some(look) => (look.scale == ScaleFactor::ONE).then(|| look.reach(channel_step)),
            None => Some(Dp::ZERO),
        })
        .flatten()
    }

    pub(super) fn interaction_is_still(&self, index: usize) -> bool {
        self.with_still_interaction(index, |_| ()).is_some()
    }

    fn with_still_interaction<R>(
        &self,
        index: usize,
        on_still: impl FnOnce(Option<&AnimatedAppearance>) -> R,
    ) -> Option<R> {
        let node = &self.nodes[index];
        let styles = self.interaction_styles(index);
        if node.interaction_observer.is_none() && styles.is_none() {
            return Some(on_still(None));
        }
        let state = self.interaction_state_at(index, &self.painting.hovered_within);
        if (node.interaction_observer.as_ref()).is_some_and(|observer| observer.peek() != state) {
            return None;
        }
        let Some(styles) = styles else {
            return Some(on_still(None));
        };
        let look = styles.appearance(state);
        let animated = self.painting.interaction_visuals.get(&node.id);
        let changing = animated.is_some_and(|animated| {
            animated.animation.is_running() || animated.animation.target() != look
        });
        (!changing).then(|| on_still(Some(&look)))
    }

    pub(super) fn state_material(
        rect: Rect,
        appearance: Option<&AnimatedAppearance>,
        stretch: Transform,
    ) -> Option<MaterialCommands> {
        let material = appearance?.material.as_ref()?;
        Some(paint::material::commands(rect, material.value(), stretch))
    }

    pub(super) fn painted_bounds(&self, index: usize) -> Rect {
        let bounds = self.layout[index].rect;
        match self.painting.interaction_visuals.get(&self.nodes[index].id) {
            Some(styled) => {
                let scale = styled.animation.get().scale.get();
                paint::scale::about(bounds, scale).map_or(bounds, |scaled| scaled.rect(bounds))
            }
            None => bounds,
        }
    }

    pub(super) fn sanitize_interactions(&mut self) {
        if self.routing.focus.node().is_none() && self.routing.pointers.is_empty() {
            return;
        }
        let is_enabled = |id: NodeId| {
            self.tree_index
                .index_of(id)
                .is_some_and(|index| !self.input_disabled(index))
        };
        let focus_disabled = (self.routing.focus.node()).is_some_and(|id| !is_enabled(id));
        let unreached: Vec<(PointerId, BTreeSet<NodeId>)> = (self.routing.pointers.iter())
            .map(|(&pointer, state)| {
                let kind = pointer.input_kind();
                let unreached = (state.nodes().chain(state.over()))
                    .filter(|&id| {
                        !self
                            .tree_index
                            .index_of(id)
                            .is_some_and(|index| self.reaches(index, kind))
                    })
                    .chain(state.hover_target().filter(|&id| !is_enabled(id)))
                    .collect();
                (pointer, unreached)
            })
            .collect();
        if focus_disabled {
            self.routing.focus.set_pressed_key(None);
        }
        let mut captures_ended = false;
        for (pointer, unreached) in &unreached {
            let captured = (self.routing.pointers.get(pointer))
                .is_some_and(|state| state.nodes().any(|id| unreached.contains(&id)));
            if captured {
                self.end_captures_of(*pointer, |id| unreached.contains(&id));
                captures_ended = true;
            }
        }
        if captures_ended {
            self.cancel_text_drag();
        }
        for (pointer, unreached) in &unreached {
            let hover =
                (self.routing.pointers.get_mut(pointer)).and_then(|state| state.hover.as_mut());
            if let Some(hover) = hover {
                hover.over = hover.over.filter(|id| !unreached.contains(id));
                hover.target = hover.target.filter(|id| !unreached.contains(id));
            }
        }
    }

    pub(super) fn interaction_input(&mut self, input: &InputEvent) -> bool {
        match input {
            InputEvent::CancelPointer => {
                self.cancel_pointer(PointerId::Primary);
                true
            }
            InputEvent::TouchCancel(touch) => {
                self.cancel_pointer(PointerId::Touch(*touch));
                true
            }
            InputEvent::WindowFocus(focused) => {
                if self.window_focused == *focused {
                    return true;
                }
                self.window_focused = *focused;
                if !focused {
                    self.cancel_pointers();
                    self.routing.focus.set_pressed_key(None);
                    self.routing.window_menu_key = WindowMenuKey::Up;
                    self.cancel_text_drag();
                }
                self.redraw = true;
                true
            }
            InputEvent::KeyRelease(key) => {
                self.release_key_at_graft(*key);
                self.routing.window_menu_key.release(*key);
                if self.routing.focus.pressed_key() == Some(*key) {
                    self.routing.focus.set_pressed_key(None);
                    self.redraw = true;
                }
                true
            }
            _ => false,
        }
    }

    pub(super) fn move_focus_with_source(&mut self, node: NodeId, source: FocusSource) {
        self.redraw |= self.routing.focus.move_with_source(node, source);
    }

    pub(super) fn focus_shows_on(&self, index: usize) -> bool {
        matches!(
            self.routing.focus.source(),
            None | Some(FocusSource::Key | FocusSource::Assistive)
        ) || matches!(self.nodes[index].kind, NodeKind::TextInput { .. })
    }

    pub(super) fn activate_node(&mut self, node: NodeId, at: Option<Point>) {
        let activate = self
            .tree_index
            .index_of(node)
            .and_then(|index| self.nodes[index].gestures.activate().cloned());
        if let Some(activate) = activate {
            activate.borrow_mut()(Activation {
                position: at,
                modifiers: self.routing.modifiers,
            });
            self.redraw = true;
        }
    }

    pub(super) fn begin_keyboard_activation(&mut self, key: Key) -> bool {
        let Some(id) = self.routing.focus.node().filter(|_| self.window_focused) else {
            return false;
        };
        if self.routing.focus.pressed_key() == Some(key) {
            return false;
        }
        if !self.routing.node_activates(id) {
            return false;
        }
        self.routing.focus.set_pressed_key(Some(key));
        self.redraw = true;
        true
    }
}

impl PaintOutput {
    pub(super) fn open_state(
        &mut self,
        rect: Rect,
        appearance: Option<&AnimatedAppearance>,
        unwind: &mut paint::Unwind,
    ) {
        let Some(appearance) = appearance else {
            return;
        };
        paint::scale::paint(&mut self.canvas, appearance.scale.get(), rect, unwind);
        if appearance.opacity.get() < 1.0 {
            paint::opacity::paint(&mut self.canvas, appearance.opacity, unwind);
        }
    }
    pub(super) fn paint_state_tint(&mut self, rect: Rect, tint: Option<&Tint>) {
        let Some(tint) = tint.filter(|tint| tint.color.color.alpha() > 0.0) else {
            return;
        };
        self.canvas.push(DrawCommand::Fill {
            shape: RoundedRect::new(rect, tint.corners).into(),
            brush: tint.color.color.into(),
        });
    }
    pub(super) fn paint_state_outline(
        &mut self,
        rect: Rect,
        appearance: Option<&AnimatedAppearance>,
    ) {
        let Some(outline) = appearance.and_then(|appearance| appearance.outline.as_ref()) else {
            return;
        };
        let stroke = outline.stroke.value();
        if stroke.paints() {
            self.canvas.push(DrawCommand::Stroke {
                shape: Shape::rounded(rect, outline.radius),
                stroke: stroke.clone().translated(Point::new(rect.x, rect.y)),
            });
        }
    }
}
