// SPDX-License-Identifier: GPL-3.0-only

use crate::bridge::{self, BridgeError, LeafPlacement, Recording, TransformMapping};
use crate::decoded_images::DecodedImages;
use crate::effect_registry::{EffectRegistry, LeafEffects, PlannedEffects};
use crate::failure::Failures;
use crate::packet_cache::{PacketCache, RecordedFor, RecordedScale};
use crate::paint::StreamFrames;
use crate::source_filters::SourceFilters;
use crate::text::TextPainting;
use crate::text::{DestinationOpacity, ScopeTarget};
use lavashell_core::scene::Affine;
use lavashell_core::scene::tree::{
    GroupValues, NamespaceId, NodeKey, Packet, PaintVisitor, PlacedLeaf, Presented,
};
use lavashell_core::surface::SurfaceId;
use lavashell_draw::{FrameSession, LeafDraft, RetainedLeaf};
use lavashell_effect_quality::DrawTimeKey;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;

pub(crate) enum Planned<'a> {
    Group {
        values: GroupValues,
        steps: Vec<Planned<'a>>,
    },
    Retained(RetainedLeaf),
    Recorded {
        key: NodeKey,
        packet: &'a Packet,
        placement: LeafPlacement,
    },
}

#[derive(Clone, Copy)]
pub(crate) struct LeafRecorder<'r> {
    pub surface: SurfaceId,
    pub failures: &'r Failures,
    pub streams: &'r StreamFrames,
    pub effects: &'r EffectRegistry,
    pub source_filters: &'r SourceFilters,
    pub text: &'r TextPainting,
    pub images: &'r DecodedImages,
    pub planned: Option<&'r PlannedEffects>,
    pub unmeasurable: &'r RefCell<Vec<DrawTimeKey>>,
}

impl<'r> LeafRecorder<'r> {
    fn recording(self, key: NodeKey, placement: LeafPlacement) -> Recording<'r> {
        let effects = LeafEffects {
            registry: self.effects,
            planned: self.planned,
            unmeasurable: self.unmeasurable,
            surface: self.surface,
            leaf: key,
            ordinal: Cell::new(0),
        };
        Recording::new(self, effects, placement)
    }

    pub fn record_steps(self, steps: &[Planned<'_>], leaf: &mut LeafDraft) {
        for step in steps {
            match step {
                Planned::Group { values, steps } => {
                    if let Err(failure) = self.record_group(*values, steps, leaf) {
                        self.failures.record_caused(failure.failure(), &failure);
                    }
                }
                Planned::Retained(retained) => leaf.place_retained(retained),
                Planned::Recorded {
                    key,
                    packet,
                    placement,
                } => self
                    .recording(*key, *placement)
                    .record(packet.commands(), leaf),
            }
        }
    }

    fn record_group(
        self,
        values: GroupValues,
        steps: &[Planned<'_>],
        leaf: &mut LeafDraft,
    ) -> Result<(), BridgeError> {
        let transform = match bridge::transform_mapping(values.transform)? {
            TransformMapping::Shown(transform) => transform,
            TransformMapping::Collapsed => return Ok(()),
        };
        let clip = values.clip.map(bridge::rounded_rect).transpose()?;
        let mut faded = Ok(());
        leaf.transformed(transform, |moved| {
            let mut inside = |shown: &mut LeafDraft| match values.fade() {
                Some(opacity) => {
                    faded = bridge::record_opacity(opacity, shown, |group| {
                        self.record_steps(steps, group);
                    });
                }
                None => self.record_steps(steps, shown),
            };
            match clip {
                Some(clip) => moved.clipped(clip, inside),
                None => inside(moved),
            }
        });
        faded
    }
}

struct GroupFrame<'a> {
    values: Option<GroupValues>,
    below: DestinationOpacity,
    steps: Vec<Planned<'a>>,
}

struct Walk<'p, 'a> {
    recorder: LeafRecorder<'p>,
    dp_to_output: Affine,
    session: &'p mut FrameSession,
    cache: &'p mut PacketCache,
    frame: GroupFrame<'a>,
    shown: HashSet<NodeKey>,
}

pub(crate) fn plan<'a>(
    recorder: LeafRecorder<'_>,
    tree: Presented<'a>,
    dp_to_output: Affine,
    session: &mut FrameSession,
    cache: &mut PacketCache,
) -> Vec<Planned<'a>> {
    let mut walk = Walk {
        recorder,
        dp_to_output,
        session,
        cache,
        frame: GroupFrame {
            values: None,
            below: DestinationOpacity::Opaque,
            steps: Vec::new(),
        },
        shown: HashSet::new(),
    };
    tree.paint_order().walk(&mut walk);
    let Walk {
        frame,
        shown,
        cache,
        ..
    } = walk;
    cache.retain_shown(recorder.surface, &shown);
    frame.steps
}

impl<'a> Walk<'_, 'a> {
    fn open(&mut self, values: Option<GroupValues>) -> GroupFrame<'a> {
        let target = (values.and_then(GroupValues::fade))
            .map_or(ScopeTarget::Destination, |_fade| ScopeTarget::OwnLayer);
        let inner = GroupFrame {
            values,
            below: self.frame.below.inside_scope(target),
            steps: Vec::new(),
        };
        std::mem::replace(&mut self.frame, inner)
    }

    fn retained(
        &mut self,
        leaf: &PlacedLeaf<'a>,
        placement: LeafPlacement,
    ) -> Option<RetainedLeaf> {
        let surface = self.recorder.surface;
        let generation = leaf.packet.generation();
        if let Some(cached) = self.cache.leaf(surface, leaf.key, &generation, placement) {
            return Some(cached);
        }
        let recording = self.recorder.recording(leaf.key, placement);
        let recorded =
            (self.session).record_retained(|draft| recording.record(leaf.packet.commands(), draft));
        let retained = match recorded {
            Ok(retained) => retained,
            Err(failure) => {
                (self.recorder.failures).record_caused((&failure).into(), &failure);
                return None;
            }
        };
        let scale = if recording.depends_on_scale() {
            RecordedScale::PixelsPerDp(placement.pixels_per_dp)
        } else {
            RecordedScale::Any
        };
        let recorded_for = RecordedFor {
            scale,
            below: placement.below,
        };
        (self.cache).keep(
            surface,
            leaf.key,
            generation,
            recorded_for,
            retained.clone(),
        );
        Some(retained)
    }
}

impl<'a> PaintVisitor<'a> for Walk<'_, 'a> {
    type Saved = GroupFrame<'a>;

    fn group(&mut self, _: NodeKey, values: GroupValues, _: Affine) -> GroupFrame<'a> {
        self.open(Some(values))
    }

    fn graft(&mut self, _: NodeKey, _: NamespaceId) -> GroupFrame<'a> {
        self.open(None)
    }

    fn leaf(&mut self, leaf: PlacedLeaf<'a>) {
        let _whether_newly_shown_is_not_needed = self.shown.insert(leaf.key);
        let world = self.dp_to_output.then(leaf.world);
        match bridge::transform_mapping(world) {
            Ok(TransformMapping::Collapsed) => return,
            Ok(TransformMapping::Shown(_)) => {}
            Err(_reported_where_the_frame_composes_it) => {}
        }
        let placement = LeafPlacement {
            pixels_per_dp: world.stretch(),
            below: self.frame.below,
        };
        if !leaf.packet.footprint().cacheable {
            self.cache.stats.uncached_leaves += 1;
            self.frame.steps.push(Planned::Recorded {
                key: leaf.key,
                packet: leaf.packet,
                placement,
            });
            return;
        }
        if let Some(retained) = self.retained(&leaf, placement) {
            self.frame.steps.push(Planned::Retained(retained));
        }
    }

    fn exit(&mut self, outer: GroupFrame<'a>) {
        let inner = std::mem::replace(&mut self.frame, outer);
        match inner.values {
            Some(values) => self.frame.steps.push(Planned::Group {
                values,
                steps: inner.steps,
            }),
            None => self.frame.steps.extend(inner.steps),
        }
    }
}
