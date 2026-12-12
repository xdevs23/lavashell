// SPDX-License-Identifier: GPL-3.0-only
use super::View;
use super::moving::Moving;
use super::output::GroupId;
use super::sweep::Sweep;
use crate::reactive::{Phase, Scope, untracked};
use crate::scene::Affine;
use crate::scene::tree::{Clamp, Slot, TransformMotion};
use crate::scroll::ScrollState;
use crate::ui::NodeId;
use crate::units::Dp;
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Clone)]
pub(super) struct ScrollFollower {
    pub group: GroupId,
    scroll: ScrollState,
    clamp: Clamp,
    stretch: Dp,
    pub component: Option<NodeId>,
    pub painted: Slot<Affine>,
    covers: Option<Sweep>,
}

impl ScrollFollower {
    pub fn new(group: GroupId, scroll: ScrollState, clamp: Clamp, stretch: Dp) -> Self {
        let painted = untracked(|| scroll_slot(&scroll, clamp, stretch));
        Self {
            group,
            scroll,
            clamp,
            stretch,
            component: None,
            painted,
            covers: None,
        }
    }

    pub fn in_component(self, id: NodeId) -> Self {
        Self {
            component: self.component.or(Some(id)),
            ..self
        }
    }

    fn slot(&self) -> Slot<Affine> {
        scroll_slot(&self.scroll, self.clamp, self.stretch)
    }

    fn unsettled(&self, slot: &Slot<Affine>) -> bool {
        self.covers.is_some() && !slot.moves() && *slot != self.painted
    }

    fn shows_culled_children(&self, slot: &Slot<Affine>) -> bool {
        self.covers.is_some_and(|covers| {
            Sweep::of(slot, self.clamp.axis).is_none_or(|sweep| !sweep.within(covers))
        })
    }
}

pub(super) fn active_clamp(scroll: &ScrollState, clamp: Clamp, stretch: Dp) -> Clamp {
    if stretch > Dp::ZERO && scroll.passes_edges() {
        Clamp {
            min: clamp.min - stretch,
            max: clamp.max + stretch,
            ..clamp
        }
    } else {
        clamp
    }
}

fn scroll_slot(scroll: &ScrollState, clamp: Clamp, stretch: Dp) -> Slot<Affine> {
    let clamp = active_clamp(scroll, clamp, stretch);
    match scroll.tracked_animation() {
        Some(animation) => match animation.playing() {
            Some(playing) => Slot::Motion(Box::new(TransformMotion::Clamp {
                offset: (*playing).clone(),
                clamp,
            })),
            None => Slot::Value(clamp.affine(animation.peek() + scroll.tracked_overscroll())),
        },
        None => Slot::Value(clamp.affine(scroll.unclamped_offset())),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Presentation {
    New,
    Repeated,
}

#[derive(Clone, Copy)]
pub(super) enum Settling {
    Root,
    Component(NodeId),
}

#[derive(Default)]
pub(super) struct ScrollFollowers {
    groups: Vec<ScrollFollower>,
    scope: Scope,
    slots: BTreeMap<GroupId, Slot<Affine>>,
    presentation: Option<Duration>,
    unsettled: bool,
}

impl ScrollFollowers {
    pub fn push(&mut self, follower: ScrollFollower) {
        self.groups.push(follower);
    }

    pub fn record_culling(&mut self, group: GroupId, covers: Sweep) {
        let painted = (self.groups.iter_mut()).rfind(|follower| follower.group == group);
        if let Some(follower) = painted {
            follower.covers = Some(covers);
        }
    }

    pub fn clear(&mut self) {
        self.groups.clear();
    }

    pub fn exchange(&mut self, groups: &mut Vec<ScrollFollower>) {
        std::mem::swap(&mut self.groups, groups);
    }

    pub fn peek_presentation(&self, presentation: Duration) -> Presentation {
        if self.presentation == Some(presentation) {
            Presentation::Repeated
        } else {
            Presentation::New
        }
    }

    pub fn record_presentation(&mut self, presentation: Duration) {
        self.presentation = Some(presentation);
    }

    pub fn advance_presentation(&mut self, presentation: Duration) -> Presentation {
        if self.presentation.replace(presentation) == Some(presentation) {
            Presentation::Repeated
        } else {
            Presentation::New
        }
    }

    pub fn settling(&self, presentation: Presentation) -> impl Iterator<Item = Settling> + '_ {
        let presented = presentation == Presentation::New;
        self.groups.iter().filter_map(move |follower| {
            let slot = untracked(|| follower.slot());
            let last = self.slots.get(&follower.group);
            let stable = last.is_none_or(|last| last.moves() || presented && *last == slot);
            (follower.shows_culled_children(&slot) || follower.unsettled(&slot) && stable)
                .then_some(match follower.component {
                    Some(id) => Settling::Component(id),
                    None => Settling::Root,
                })
        })
    }

    pub fn has_settling(&self, presentation: Presentation) -> bool {
        self.settling(presentation).next().is_some()
    }

    pub fn shows_culled_children(&self) -> bool {
        self.groups.iter().any(|follower| {
            let slot = untracked(|| follower.slot());
            follower.shows_culled_children(&slot)
        })
    }

    pub fn needs_repaint(&self) -> bool {
        self.shows_culled_children() || self.unsettled && !self.scope.is_dirty()
    }

    pub fn changed_groups(&self) -> impl Iterator<Item = GroupId> + '_ {
        self.groups.iter().filter_map(|follower| {
            let slot = untracked(|| follower.slot());
            let last = self.slots.get(&follower.group);
            (last != Some(&slot)).then_some(follower.group)
        })
    }

    pub fn refresh(&mut self, moving: &mut Moving) {
        let scope = self.scope.clone();
        let groups = &self.groups;
        let slots = scope.track(Phase::Paint, || {
            (groups.iter())
                .map(|follower| (follower.group, follower.slot()))
                .collect::<BTreeMap<_, _>>()
        });
        self.unsettled = (self.groups.iter()).any(|follower| {
            slots
                .get(&follower.group)
                .is_some_and(|slot| follower.unsettled(slot))
        });
        moving.rebind(&slots);
        self.slots = slots;
    }

    pub fn needs_frame(&self) -> bool {
        self.unsettled || self.scope.is_dirty()
    }

    pub fn has_pending_changes(&self) -> bool {
        self.scope.is_dirty() || self.shows_culled_children()
    }

    pub fn slots(&self) -> &BTreeMap<GroupId, Slot<Affine>> {
        &self.slots
    }
}

impl Extend<ScrollFollower> for ScrollFollowers {
    fn extend<I: IntoIterator<Item = ScrollFollower>>(&mut self, groups: I) {
        self.groups.extend(groups);
    }
}

impl View {
    pub(super) fn settle_followers(&mut self, presentation: Presentation) {
        let settling: Vec<_> = self.followers.settling(presentation).collect();
        for target in settling {
            match target {
                Settling::Root => self.redraw = true,
                Settling::Component(id) => {
                    let component = self
                        .tree_index
                        .index_of(id)
                        .and_then(|index| self.nodes[index].component.as_ref());
                    if let Some(component) = component {
                        component.scope.invalidate(Phase::Paint);
                    }
                }
            }
        }
    }
}
