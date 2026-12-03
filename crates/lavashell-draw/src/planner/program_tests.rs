// SPDX-License-Identifier: GPL-3.0-only
use super::{ExecutionPlan, FramePlanner};
use crate::DrawError;
use crate::blend::BlendMode;
use crate::geometry::{CornerRadii, PixelExtent, PixelRect, RoundedRect};
use crate::primitive::PrimitiveOp;
use crate::program::{Program, ProgramCall, ReadsCoverage, ReadsDestination};
use crate::scalar::{NonNegativeScalar, UnitInterval};
use crate::scene::{FrameSession, Group, LeafDraft};

struct Waves;

impl Program for Waves {
    type Parameters = [f32; 2];
    type Element = ();
    type Reads = ReadsCoverage;
}

struct Inverted;

impl Program for Inverted {
    type Parameters = ();
    type Element = ();
    type Reads = ReadsDestination;
}

fn plan_of(build: impl FnOnce(&mut LeafDraft)) -> Result<ExecutionPlan, DrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(64, 48)?);
    draft.draw(build);
    FramePlanner::default().plan(draft.finish_borrowed())
}

fn region() -> Result<RoundedRect, DrawError> {
    Ok(RoundedRect::new(
        PixelRect::from_edges(4.0, 4.0, 60.0, 44.0)?,
        CornerRadii::uniform(9.0)?,
    ))
}

fn waves() -> ProgramCall<Waves> {
    ProgramCall::new([0.25, 3.0], [], ReadsCoverage)
}

fn inverted() -> ProgramCall<Inverted> {
    let below = ReadsDestination {
        reach: NonNegativeScalar::ZERO,
        blur: None,
    };
    ProgramCall::new((), [], below)
}

#[test]
fn a_coverage_program_draws_over_the_destination_in_the_root_target() -> Result<(), DrawError> {
    let region = region()?;
    let plan = plan_of(|leaf| leaf.run_program(region, waves()))?;
    assert_eq!(plan.offscreen_target_count(), 0);
    assert_eq!(plan.metrics().pass_count, 1);
    assert_eq!(
        (plan.ops().iter())
            .map(PrimitiveOp::blend)
            .collect::<Vec<_>>(),
        [BlendMode::SrcOver]
    );
    Ok(())
}

#[test]
fn an_opacity_group_around_a_coverage_program_folds_into_it() -> Result<(), DrawError> {
    let region = region()?;
    let faded = Group::with_opacity(UnitInterval::new(0.4)?);
    let plan = plan_of(|leaf| leaf.grouped(faded, |inside| inside.run_program(region, waves())))?;
    assert_eq!(plan.metrics().folded_groups, 1);
    assert_eq!(plan.offscreen_target_count(), 0);
    assert_eq!(
        (plan.ops().iter())
            .map(|op| op.group_opacity().map(UnitInterval::get))
            .collect::<Vec<_>>(),
        [Some(0.4)]
    );
    Ok(())
}

#[test]
fn an_opacity_group_around_a_destination_program_keeps_its_own_target() -> Result<(), DrawError> {
    let region = region()?;
    let faded = Group::with_opacity(UnitInterval::new(0.4)?);
    let plan = plan_of(|leaf| {
        leaf.grouped(faded, |inside| inside.run_program(region, inverted()));
    })?;
    assert_eq!(plan.metrics().folded_groups, 0);
    assert_eq!(plan.offscreen_target_count(), 1);
    assert_eq!(
        (plan.ops().iter())
            .map(PrimitiveOp::blend)
            .collect::<Vec<_>>(),
        [BlendMode::Src]
    );
    Ok(())
}
