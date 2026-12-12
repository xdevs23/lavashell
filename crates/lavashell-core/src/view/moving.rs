// SPDX-License-Identifier: GPL-3.0-only
use super::output::GroupId;
use crate::geometry::{Point, Rect};
use crate::scene::tree::Slot;
use crate::scene::{Affine, Transform};
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Clone)]
pub(super) struct MovingGroup {
    id: GroupId,
    parent: Option<GroupId>,
    outer: Transform,
    transform: Slot<Affine>,
    painted: Transform,
    follower: bool,
}

fn compose(outer: Affine, inner: Affine) -> Affine {
    match (Transform::try_of(outer), Transform::try_of(inner)) {
        (Some(outer), Some(inner)) => outer.then(inner).affine(),
        _ => outer.then(inner),
    }
}

impl MovingGroup {
    fn delta(&self, at: Affine) -> Affine {
        if at == self.painted.affine() {
            return Affine::IDENTITY;
        }
        let moved = compose(self.outer.affine(), at);
        let undone = compose(moved, self.painted.inverse().affine());
        compose(undone, self.outer.inverse().affine())
    }

    fn rest_affine(&self) -> Affine {
        self.delta(self.transform.end())
    }

    fn shown_at(&self, now: Duration) -> Affine {
        self.delta(self.transform.at(now))
    }
}

pub(super) struct Moving {
    groups: Vec<MovingGroup>,
    pub current: Option<GroupId>,
    pub current_follower: Option<GroupId>,
    in_follower: bool,
    in_non_follower: bool,
    shown: BTreeMap<GroupId, Affine>,
    follower_shown: BTreeMap<GroupId, Affine>,
    around: Affine,
}

impl Default for Moving {
    fn default() -> Self {
        Self {
            groups: Vec::new(),
            current: None,
            current_follower: None,
            in_follower: false,
            in_non_follower: false,
            shown: BTreeMap::new(),
            follower_shown: BTreeMap::new(),
            around: Affine::IDENTITY,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum GroupMotion {
    Still,
    Moving {
        around: Option<GroupId>,
        around_follower: Option<GroupId>,
    },
}

impl Moving {
    pub fn open(
        &mut self,
        id: GroupId,
        outer: Transform,
        transform: &Slot<Affine>,
        now: Duration,
    ) -> GroupMotion {
        if !transform.moves() {
            return GroupMotion::Still;
        }
        self.follow(id, outer, transform, now)
    }

    pub fn open_unapplied(
        &mut self,
        id: GroupId,
        outer: Transform,
        transform: &Slot<Affine>,
    ) -> GroupMotion {
        if !transform.moves()
            && matches!(transform, Slot::Value(affine) if *affine == Affine::IDENTITY)
        {
            return GroupMotion::Still;
        }
        self.groups.push(MovingGroup {
            id,
            parent: self.current,
            outer,
            transform: transform.clone(),
            painted: Transform::IDENTITY,
            follower: false,
        });
        GroupMotion::Moving {
            around: self.current.replace(id),
            around_follower: self.current_follower,
        }
    }

    pub fn follow(
        &mut self,
        id: GroupId,
        outer: Transform,
        transform: &Slot<Affine>,
        now: Duration,
    ) -> GroupMotion {
        self.push_group(id, outer, transform, now, false)
    }

    pub fn follow_scroll(
        &mut self,
        id: GroupId,
        outer: Transform,
        transform: &Slot<Affine>,
        now: Duration,
    ) -> GroupMotion {
        self.push_group(id, outer, transform, now, true)
    }

    fn push_group(
        &mut self,
        id: GroupId,
        outer: Transform,
        transform: &Slot<Affine>,
        now: Duration,
        follower: bool,
    ) -> GroupMotion {
        let Some(painted) = Transform::try_of(transform.at(now)) else {
            return GroupMotion::Still;
        };
        self.groups.push(MovingGroup {
            id,
            parent: self.current,
            outer,
            transform: transform.clone(),
            painted,
            follower,
        });
        let around = self.current.replace(id);
        let around_follower = if follower {
            self.current_follower.replace(id)
        } else {
            self.current_follower
        };
        GroupMotion::Moving {
            around,
            around_follower,
        }
    }

    pub fn close(&mut self, opened: GroupMotion) {
        if let GroupMotion::Moving {
            around,
            around_follower,
        } = opened
        {
            self.current = around;
            self.current_follower = around_follower;
        }
    }

    pub fn into_groups(self) -> Vec<MovingGroup> {
        self.groups
    }

    pub fn has_active_motion(&self) -> bool {
        self.groups.iter().any(|group| group.transform.moves())
    }

    pub fn inside(&self) -> Self {
        Self {
            around: compose(self.around, self.rest_of(self.current)),
            in_follower: self.in_follower(),
            in_non_follower: self.in_non_follower || self.has_non_follower_in(self.current),
            ..Self::default()
        }
    }

    pub fn in_follower(&self) -> bool {
        self.in_follower || self.current_follower.is_some()
    }

    pub fn defers_clips(&self, group: Option<GroupId>, text_geometry: bool) -> bool {
        self.in_non_follower
            || self.has_non_follower_in(group)
            || text_geometry && (self.in_follower || group.is_some())
    }

    fn has_non_follower_in(&self, mut group: Option<GroupId>) -> bool {
        while let Some(id) = group {
            let Some(entry) = self.groups.iter().rev().find(|entry| entry.id == id) else {
                return false;
            };
            if !entry.follower {
                return true;
            }
            group = entry.parent;
        }
        false
    }
    pub fn at_rest(&self, transform: Transform) -> Transform {
        self.at_rest_in(None, transform)
    }

    pub fn at_rest_in(&self, group: Option<GroupId>, transform: Transform) -> Transform {
        let rest = compose(self.around, self.rest_of(group.or(self.current)));
        Transform::try_of(rest)
            .unwrap_or(Transform::IDENTITY)
            .then(transform)
    }

    fn rest_of(&self, group: Option<GroupId>) -> Affine {
        let mut rest = Affine::IDENTITY;
        let mut wanted = group;
        for group in self.groups.iter().rev() {
            if wanted == Some(group.id) {
                rest = compose(group.rest_affine(), rest);
                wanted = group.parent;
            }
        }
        rest
    }

    pub fn place(&mut self, groups: &[MovingGroup], moved: Transform) {
        let around = self.current;
        self.groups.extend(groups.iter().map(|group| MovingGroup {
            parent: group.parent.or(around),
            outer: moved.then(group.outer),
            ..group.clone()
        }));
    }

    pub fn adopt(&mut self, inside: Self) {
        let around = self.current;
        self.groups
            .extend(inside.groups.into_iter().map(|group| MovingGroup {
                parent: group.parent.or(around),
                ..group
            }));
    }

    pub fn rebind(&mut self, slots: &BTreeMap<GroupId, Slot<Affine>>) {
        for group in &mut self.groups {
            if let Some(slot) = slots.get(&group.id) {
                group.transform = slot.clone();
            }
        }
    }

    pub fn rebind_group(&mut self, id: GroupId, slot: &Slot<Affine>) {
        for group in self.groups.iter_mut().filter(|group| group.id == id) {
            group.transform = slot.clone();
        }
    }

    pub fn present(&mut self, now: Duration) {
        self.shown.clear();
        self.follower_shown.clear();
        for group in &self.groups {
            let parent = (group.parent).map_or(Affine::IDENTITY, |parent| self.shown[&parent]);
            let shown = group.shown_at(now);
            let _none_after_the_clear = self.shown.insert(group.id, compose(parent, shown));
            let parent_follower =
                (group.parent).map_or(Affine::IDENTITY, |parent| self.follower_shown[&parent]);
            let own_follower = if group.follower {
                shown
            } else {
                Affine::IDENTITY
            };
            let _none_after_the_clear = self
                .follower_shown
                .insert(group.id, compose(parent_follower, own_follower));
        }
    }

    pub fn painted(&self, group: Option<GroupId>, at: Point) -> Point {
        let Some(shown) = self.map(group) else {
            return at;
        };
        if shown == Affine::IDENTITY {
            return at;
        }
        shown.inverse().map_or(at, |inverse| inverse.map_point(at))
    }

    pub fn shown(&self, group: Option<GroupId>, rect: Rect) -> Rect {
        let Some(shown) = self.map(group) else {
            return rect;
        };
        if shown == Affine::IDENTITY {
            return rect;
        }
        shown.map_rect(rect)
    }

    pub fn shown_follower(&self, group: Option<GroupId>, rect: Rect) -> Rect {
        let Some(shown) = group.and_then(|group| self.follower_shown.get(&group).copied()) else {
            return rect;
        };
        if shown == Affine::IDENTITY {
            return rect;
        }
        shown.map_rect(rect)
    }

    pub fn is_within(&self, mut group: Option<GroupId>, ancestor: GroupId) -> bool {
        while let Some(id) = group {
            if id == ancestor {
                return true;
            }
            group = (self.groups.iter().rev())
                .find(|entry| entry.id == id)
                .and_then(|entry| entry.parent);
        }
        false
    }

    pub fn rested(&self, group: Option<GroupId>, rect: Rect) -> Rect {
        let transform = compose(self.around, self.rest_of(group));
        if transform == Affine::IDENTITY {
            return rect;
        }
        transform.map_rect(rect)
    }

    fn map(&self, group: Option<GroupId>) -> Option<Affine> {
        group.and_then(|group| self.shown.get(&group).copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::{Animatable, MotionSpec, Playing, Program, Timing, Tween, Vector};
    use crate::geometry::Viewport;
    use crate::scene::tree::TransformMotion;
    use crate::test_error::{Required, TestResult};
    use crate::ui::NodeId;
    use crate::units::Dp;

    #[test]
    fn input_maps_through_the_inverse_while_a_group_slot_rotates() -> TestResult {
        let turn = Affine::rotate(std::f64::consts::FRAC_PI_2);
        let program = Program::Target {
            from: Affine::IDENTITY.vector()?,
            to: turn.vector()?,
            velocity: Vector::try_new([0.0; 6])?,
            spec: MotionSpec::Tween(Tween::new(Duration::from_millis(100))),
            step: Affine::visible_step(Viewport::default().pixel()),
        };
        let timing = Timing::from_start(Duration::ZERO);
        let playing = Playing::new(turn, program, timing)?;
        let slot = Slot::Motion(Box::new(TransformMotion::Affine(playing)));
        let group = GroupId::Content(NodeId(1));
        let mut moving = Moving::default();
        let opened = moving.follow(group, Transform::IDENTITY, &slot, Duration::ZERO);
        moving.close(opened);
        let at_half = Duration::from_millis(50);
        moving.present(at_half);
        let at = Point::new(Dp::new(10.0), Dp::new(20.0));
        let expected = slot
            .at(at_half)
            .inverse()
            .required("half-turn affine is invertible")?
            .map_point(at);
        assert_eq!(moving.painted(Some(group), at), expected);
        Ok(())
    }

    #[test]
    fn input_falls_back_to_painted_point_when_a_group_transform_is_singular() {
        let slot = Slot::Value(Affine::scale(0.0, 0.0));
        let group = GroupId::Content(NodeId(1));
        let mut moving = Moving::default();
        let opened = moving.open_unapplied(group, Transform::IDENTITY, &slot);
        moving.close(opened);
        moving.present(Duration::ZERO);
        let at = Point::new(Dp::new(10.0), Dp::new(20.0));
        assert_eq!(moving.painted(Some(group), at), at);
    }
}
