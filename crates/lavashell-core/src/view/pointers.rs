// SPDX-License-Identifier: GPL-3.0-only
use super::component::index_of;
use super::gestures::{Arena, Contender, Event};
use super::input::InputRouting;
use super::propagation::Delivery;
use super::shown_cursor::CursorHit;
use super::{Hit, InputEvent, InputTime, PassiveHit, TouchSample, View, WindowRegionHit, gestures};
use crate::geometry::Point;
use crate::ui::{InputKind, NodeId, PointerId, PointerKind};
use crate::window::{WindowGrab, WindowState};

#[derive(Default)]
pub(super) struct Pointer {
    pub hover: Option<Hover>,
    arena: Option<Arena>,
}

#[derive(Clone, Copy)]
pub(super) struct Hover {
    pub at: Point,
    pub over: Option<NodeId>,
    pub target: Option<NodeId>,
}

impl Pointer {
    pub fn over(&self) -> Option<NodeId> {
        self.hover?.over
    }

    pub fn hover_target(&self) -> Option<NodeId> {
        self.hover?.target
    }

    pub fn hovered(&self) -> impl Iterator<Item = NodeId> {
        self.over().into_iter().chain(self.hover_target())
    }

    pub fn capture(&self) -> Option<NodeId> {
        self.arena.as_ref()?.capture()
    }

    pub fn is_scrolling(&self) -> bool {
        self.arena
            .as_ref()
            .is_some_and(|arena| arena.winner_contender() == Some(Contender::Scroll))
    }

    pub fn nodes(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.arena.iter().flat_map(Arena::nodes)
    }
}

#[derive(Clone, Copy)]
pub(super) enum PointerSample {
    Primary(Point),
    Touch(TouchSample),
}

impl PointerSample {
    pub(super) fn pointer(self) -> PointerId {
        match self {
            Self::Primary(_) => PointerId::Primary,
            Self::Touch(sample) => PointerId::Touch(sample.id),
        }
    }

    pub(super) fn at(self) -> Point {
        match self {
            Self::Primary(at) | Self::Touch(TouchSample { at, .. }) => at,
        }
    }

    pub(super) fn kind(self) -> PointerKind {
        match self {
            Self::Primary(_) => PointerKind::Mouse,
            Self::Touch(sample) => sample.kind,
        }
    }

    pub(super) fn input_kind(self) -> InputKind {
        self.pointer().input_kind()
    }

    pub(super) fn time(self) -> Option<InputTime> {
        match self {
            Self::Primary(_) => None,
            Self::Touch(sample) => Some(sample.time),
        }
    }
}

impl PointerId {
    pub(super) const fn input_kind(self) -> InputKind {
        match self {
            Self::Primary => InputKind::Pointer,
            Self::Touch(_) => InputKind::Touch,
        }
    }
}

impl View {
    pub(super) fn end_captures(&mut self, ended: impl Fn(NodeId) -> bool) {
        let pointers: Vec<_> = self.routing.pointers.keys().copied().collect();
        for pointer in pointers {
            self.end_captures_of(pointer, &ended);
        }
    }

    pub(super) fn end_captures_of(&mut self, pointer: PointerId, ended: impl Fn(NodeId) -> bool) {
        if let Some(arena) = self.routing.arena(pointer) {
            let outcome = arena.end(ended);
            self.apply_outcome(outcome);
        }
    }

    pub(super) fn withdraw_challengers(&mut self) {
        let pointers: Vec<_> = self.routing.pointers.keys().copied().collect();
        for pointer in pointers {
            let arena =
                (self.routing.pointers.get_mut(&pointer)).and_then(|state| state.arena.take());
            let Some(mut arena) = arena else {
                continue;
            };
            let outcome = arena.withdraw(|challenger| !challenger.declared(self));
            if let Some(state) = self.routing.pointers.get_mut(&pointer) {
                state.arena = Some(arena);
            }
            self.apply_outcome(outcome);
        }
    }

    pub(super) fn cancel_pointers(&mut self) {
        self.end_captures(|_| true);
        self.routing.pointers.clear();
    }

    pub(super) fn cancel_pointer(&mut self, pointer: PointerId) {
        let before = self.pointer_affects_paint(pointer);
        self.cancel_press(pointer);
        let _state_of_a_cancelled_pointer = self.routing.pointers.remove(&pointer);
        self.redraw |= pointer.hovers() || before;
    }

    fn cancel_press(&mut self, pointer: PointerId) {
        let arena = (self.routing.pointers.get_mut(&pointer)).and_then(|state| state.arena.take());
        if let Some(mut arena) = arena {
            let outcome = arena.cancel();
            self.apply_outcome(outcome);
        }
    }

    fn step_arena(&mut self, pointer: PointerId, event: Event) {
        if let Some(arena) = self.routing.arena(pointer) {
            let outcome = arena.step(event);
            self.apply_outcome(outcome);
        }
    }

    pub(super) fn step_peer(&mut self, pointer: PointerId) {
        self.step_arena(pointer, Event::Peer);
    }

    pub(super) fn press(&mut self, sample: PointerSample, input: &InputEvent) {
        let pointer = sample.pointer();
        let before = self.pointer_affects_paint(pointer);
        let focus_before = self.routing.focus.node();
        self.cancel_press(pointer);
        let hover = self.hover_at(sample);
        let state = Pointer {
            hover: Some(hover),
            arena: None,
        };
        let _state_of_the_previous_press = self.routing.pointers.insert(pointer, state);
        if pointer.hovers() {
            self.redraw = true;
        }
        let bubble = match self.deliver_at(sample.at(), input, sample.input_kind()) {
            Delivery::Bubbling(bubble) => bubble,
            Delivery::Intercepted => {
                self.redraw |= before || self.pointer_affects_paint(pointer);
                return;
            }
            Delivery::Unreached => {
                self.routing.focus.clear();
                self.redraw |= before
                    || self.routing.focus.node() != focus_before
                    || self.pointer_affects_paint(pointer);
                return;
            }
        };
        let recognizers = self.press_recognizers(sample, self.nodes[bubble.target()].id);
        let (arena, outcome) = Arena::open(sample, recognizers);
        if let Some(state) = self.routing.pointers.get_mut(&pointer) {
            if !pointer.hovers() && arena.winner_contender() == Some(Contender::Scroll) {
                state.hover = None;
            }
            state.arena = Some(arena);
        }
        self.apply_outcome(outcome);
        self.redraw |= before || self.pointer_affects_paint(pointer);
    }

    pub(super) fn move_pointer(&mut self, sample: PointerSample) {
        let pointer = sample.pointer();
        if !pointer.hovers() && !self.routing.pointers.contains_key(&pointer) {
            return;
        }
        if !pointer.hovers() && self.routing.is_scrolling(pointer) {
            self.step_arena(pointer, Event::Move(sample));
            return;
        }
        let before = self.pointer_affects_paint(pointer);
        let hover = self.hover_at(sample);
        let shown_tooltip = self.routing.shown_tooltip();
        let state = self.routing.pointers.entry(pointer).or_default();
        let hover_changed = (state.over(), state.hover_target()) != (hover.over, hover.target);
        state.hover = Some(hover);
        if pointer.hovers() {
            self.redraw |= hover_changed || self.routing.shown_tooltip() != shown_tooltip;
        }
        let capture_before = self
            .routing
            .pointers
            .get(&pointer)
            .and_then(Pointer::capture);
        self.step_arena(pointer, Event::Move(sample));
        if !pointer.hovers() {
            if let Some(state) = self.routing.pointers.get_mut(&pointer)
                && state.is_scrolling()
            {
                state.hover = None;
            }
            let capture_after = self
                .routing
                .pointers
                .get(&pointer)
                .and_then(Pointer::capture);
            let changed = hover_changed || capture_before != capture_after;
            self.redraw |= changed && (before || self.pointer_affects_paint(pointer));
        }
    }

    pub(super) fn hovered_window_grab(&self) -> Option<WindowGrab> {
        self.window_grab_at(self.routing.primary()?.hover?.at)
    }

    fn hover_at(&self, sample: PointerSample) -> Hover {
        let at = sample.at();
        Hover {
            at,
            over: self.input_target_at(at, sample.input_kind()),
            target: self.routing.hover_target_at(at),
        }
    }

    pub(super) fn release(&mut self, sample: PointerSample) {
        let pointer = sample.pointer();
        let before = self.pointer_affects_paint(pointer);
        let over = if !pointer.hovers() && self.routing.is_scrolling(pointer) {
            None
        } else {
            self.input_target_at(sample.at(), sample.input_kind())
        };
        self.step_arena(pointer, Event::Release { sample, over });
        if pointer.hovers() {
            if let Some(state) = self.routing.pointers.get_mut(&pointer) {
                state.arena = None;
            }
            self.redraw = true;
        } else {
            let _state_of_a_released_pointer = self.routing.pointers.remove(&pointer);
            self.redraw |= before;
        }
    }

    fn pointer_affects_paint(&self, pointer: PointerId) -> bool {
        let Some(state) = self.routing.pointers.get(&pointer) else {
            return false;
        };
        self.hover_affects_paint(state.over())
            || self.hover_affects_paint(state.hover_target())
            || self.capture_affects_paint(state.capture())
    }

    fn hover_affects_paint(&self, id: Option<NodeId>) -> bool {
        let Some(index) = id.and_then(|id| index_of(&self.nodes, id)) else {
            return false;
        };
        (self.parents.ancestry(index)).any(|ancestor| self.observes_interaction(ancestor))
    }

    fn capture_affects_paint(&self, id: Option<NodeId>) -> bool {
        let Some(index) = id.and_then(|id| index_of(&self.nodes, id)) else {
            return false;
        };
        self.observes_interaction(index)
    }
}

impl InputRouting {
    pub(super) fn primary(&self) -> Option<&Pointer> {
        self.pointers.get(&PointerId::Primary)
    }
    pub(super) fn is_captured(&self, id: NodeId) -> bool {
        self.pointers
            .values()
            .any(|pointer| pointer.capture() == Some(id))
    }
    pub(super) fn is_scrolling(&self, pointer: PointerId) -> bool {
        self.pointers
            .get(&pointer)
            .is_some_and(Pointer::is_scrolling)
    }
    pub(super) fn is_hovered(&self, id: NodeId) -> bool {
        (self.pointers.values()).any(|pointer| pointer.hovered().any(|hovered| hovered == id))
    }
    pub(super) fn is_pressed(&self, id: NodeId) -> bool {
        (self.pointers.values())
            .any(|pointer| pointer.capture() == Some(id) && pointer.over() == Some(id))
    }
    fn hover_target_at(&self, at: Point) -> Option<NodeId> {
        (self.uncovered_at(&self.hover_targets, at, |target| target)).map(|target| target.id)
    }
    pub(super) fn hit_at(&self, at: Point) -> Option<&Hit> {
        self.hits
            .iter()
            .rev()
            .find(|hit| hit.contains(at, &self.moving))
    }
    pub(super) fn window_grab_at(&self, at: Point, window: WindowState) -> Option<WindowGrab> {
        (self.window_regions_at(at))
            .find_map(|(region, painted)| region.region.grab_at(painted, region.content, window))
    }
    pub(super) fn window_regions_at(
        &self,
        at: Point,
    ) -> impl Iterator<Item = (&WindowRegionHit, Point)> {
        (self.window_regions.iter().rev()).filter_map(move |region| {
            let painted = region.area.painted_point_at(at, &self.moving)?;
            let covered = self
                .input_hits_above(region.input_hits_below, at)
                .next()
                .is_some();
            (!covered).then_some((region, painted))
        })
    }
    pub(super) fn shown_tooltip(&self) -> Option<NodeId> {
        let at = self.primary()?.hover?.at;
        (self.uncovered_at(&self.tooltips, at, |tooltip| tooltip)).map(|tooltip| tooltip.id)
    }
    pub(super) fn captured_cursor(&self) -> Option<CursorHit<'_>> {
        let primary = self.primary()?;
        let captured = primary.capture()?;
        match primary.hover {
            Some(hover) if hover.over == Some(captured) => self.cursor_under(hover),
            Some(_) | None => self.hit_of(captured).map(CursorHit::Input),
        }
    }
    pub(super) fn hovered_cursor(&self) -> Option<CursorHit<'_>> {
        self.cursor_under(self.primary()?.hover?)
    }
    fn cursor_under(&self, hover: Hover) -> Option<CursorHit<'_>> {
        let passive = self.uncovered_at(&self.cursor_hits, hover.at, |hit| &hit.passive);
        (passive.map(|hit| CursorHit::Passive(hit.cursor)))
            .or_else(|| self.hit_of(hover.over?).map(CursorHit::Input))
    }
    fn hit_of(&self, id: NodeId) -> Option<&Hit> {
        self.hits.iter().rev().find(|hit| hit.id == id)
    }
    fn uncovered_at<'a, T>(
        &self,
        hits: &'a [T],
        at: Point,
        passive_of: impl Fn(&T) -> &PassiveHit,
    ) -> Option<&'a T> {
        let topmost =
            (hits.iter().rev()).find(|hit| passive_of(hit).area.contains(at, &self.moving))?;
        let passive = passive_of(topmost);
        let covered =
            (self.input_hits_above(passive.input_hits_below, at)).any(|hit| hit.id != passive.id);
        (!covered).then_some(topmost)
    }
    pub(super) fn input_hits_above(&self, below: usize, at: Point) -> impl Iterator<Item = &Hit> {
        (self.hits.iter().skip(below)).filter(move |hit| hit.contains(at, &self.moving))
    }
    fn arena(&mut self, pointer: PointerId) -> Option<&mut Arena> {
        self.pointers.get_mut(&pointer)?.arena.as_mut()
    }
    pub(super) fn pressed_recognizers(&self) -> impl Iterator<Item = &dyn gestures::Recognizer> {
        (self.pointers.values())
            .filter_map(|pointer| pointer.arena.as_ref())
            .flat_map(Arena::recognizers)
    }
}
