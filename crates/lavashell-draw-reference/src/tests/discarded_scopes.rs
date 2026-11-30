// SPDX-License-Identifier: GPL-3.0-only
use super::backdrops_in_groups::{card_then_backdrop, faded, multiplying, painted};
use super::{ReferenceTestFailure, rounded};
use crate::{ReferenceBackend, ReferencePrecision};
use lavashell_draw::{
    CanvasBackend, CornerRadii, FramePlanner, FrameSession, HostTarget, LeafDraft,
    OutputColorSpace, Paint, PassKind, PixelExtent, ReadbackRequest, TargetStart, UnitInterval,
    WorkingColor, WorkingImage, WorkingTargetId,
};

#[derive(Clone, Copy, Debug)]
enum Context {
    Root,
    Fade(UnitInterval),
    BlendingGroup,
}

impl Context {
    fn draw(self, leaf: &mut LeafDraft, inside: &dyn Fn(&mut LeafDraft)) {
        match self {
            Self::Root => inside(leaf),
            Self::Fade(opacity) => faded(leaf, &[opacity], inside),
            Self::BlendingGroup => leaf.grouped(multiplying(), inside),
        }
    }
}

#[test]
fn a_discarded_scope_leaves_every_pixel_of_its_target_as_drawn_without_it()
-> Result<(), ReferenceTestFailure> {
    let whole = rounded([0.0, 0.0, 32.0, 32.0], CornerRadii::uniform(0.0)?)?;
    let after = rounded([12.0, 2.0, 30.0, 14.0], CornerRadii::uniform(3.0)?)?;
    let covering = Paint::solid(WorkingColor::from_srgb_u8(200, 30, 160, 255));
    let later = Paint::solid(WorkingColor::from_srgb_u8(250, 250, 250, 180));
    let measured = card_then_backdrop()?;
    let contexts = [
        Context::Root,
        Context::Fade(UnitInterval::new(0.5)?),
        Context::BlendingGroup,
    ];
    for context in contexts {
        let draw = |with_discarded: bool| {
            painted(|leaf| {
                context.draw(leaf, &|inside| {
                    measured(inside);
                    if with_discarded {
                        inside.discarded(|scratch| {
                            scratch.fill_rounded_rect(whole, covering.clone());
                            measured(scratch);
                        });
                    }
                    inside.fill_rounded_rect(after, later.clone());
                });
            })
        };
        assert!(
            draw(true)? == draw(false)?,
            "a discarded scope in {context:?} changed the target"
        );
    }
    Ok(())
}

struct PlannedTargets {
    scratch: Option<WorkingTargetId>,
    images: Vec<WorkingImage>,
}

fn planned_targets(
    record: impl FnOnce(&mut LeafDraft),
) -> Result<PlannedTargets, ReferenceTestFailure> {
    let extent = PixelExtent::new(32, 32)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.clear(WorkingColor::from_srgb_u8(30, 90, 200, 255));
    draft.draw(record);
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let mut planned = ReferenceBackend::new(ReferencePrecision::ExactF64);
    let mut target = HostTarget::new(extent, OutputColorSpace::WorkingRgba16F);
    let _planned_frame = planned.execute_plan(&mut target, &plan, ReadbackRequest::None)?;
    let scratch = (plan.passes().iter()).find_map(|pass| match pass {
        PassKind::Geometry(geometry)
            if geometry.start() == Some(TargetStart::CopyOf(WorkingTargetId::ROOT)) =>
        {
            Some(geometry.target())
        }
        PassKind::Geometry(_) | PassKind::BackdropBlur(_) | PassKind::CompositeTarget(_) => None,
    });
    Ok(PlannedTargets {
        scratch,
        images: planned.targets,
    })
}

#[test]
fn a_fade_inside_a_discarded_scope_reads_what_the_scope_drew_before_it()
-> Result<(), ReferenceTestFailure> {
    let whole = rounded([0.0, 0.0, 32.0, 32.0], CornerRadii::uniform(0.0)?)?;
    let covering = Paint::solid(WorkingColor::from_srgb_u8(200, 30, 160, 255));
    let (measured, half) = (card_then_backdrop()?, UnitInterval::new(0.5)?);
    let contents = |leaf: &mut LeafDraft| {
        leaf.fill_rounded_rect(whole, covering.clone());
        faded(leaf, &[half], &measured);
    };
    let on_the_target = planned_targets(contents)?;
    let discarded = planned_targets(|leaf| leaf.discarded(contents))?;
    let scratch = (discarded.scratch)
        .and_then(|scratch| discarded.images.get(scratch.slot()))
        .ok_or(ReferenceTestFailure::MissingFromPlan(
            "scratch target of the discarded scope",
        ))?;
    assert!(
        Some(scratch) == on_the_target.images.get(WorkingTargetId::ROOT.slot()),
        "the scratch of the discarded scope differs from its contents drawn on the target"
    );
    Ok(())
}
