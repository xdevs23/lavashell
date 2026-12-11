// SPDX-License-Identifier: GPL-3.0-only
use super::{
    ExecutionPlan, GeometryPass, PassKind, TargetStart, WorkingTargetId, reads_through_fades,
};
use crate::DrawError;
use crate::geometry::{PixelExtent, PixelRect};
use crate::primitive::{PrimitiveOp, PrimitivePaint};
use crate::timing::TimingLabel;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PassRelation {
    Independent,
    Dependent,
}

struct HoistedBackdrop<'timing> {
    target: WorkingTargetId,
    timed: &'timing [TimingLabel],
    read: PixelRect,
    written: PixelRect,
}

fn op_destination_read_bounds(
    op: &PrimitiveOp,
    scissor: PixelRect,
    extent: PixelExtent,
) -> Result<Option<PixelRect>, DrawError> {
    let PrimitivePaint::Program(call) = op.paint() else {
        return Ok(None);
    };
    let Some(reach) = call.read().destination_reach(extent)? else {
        return Ok(None);
    };
    let Some(written) = op
        .visible_bounds()
        .and_then(|bounds| bounds.intersect(scissor))
    else {
        return Ok(None);
    };
    Ok(Some(
        written
            .covered_pixels()
            .grown_within(reach, extent)?
            .covered_pixels(),
    ))
}

fn pass_relation(
    plan: &ExecutionPlan,
    pass: &PassKind,
    hoisted: &HoistedBackdrop<'_>,
) -> Result<PassRelation, DrawError> {
    if pass.timing_labels() != hoisted.timed {
        return Ok(PassRelation::Dependent);
    }
    let extent = plan.extent;
    match pass {
        PassKind::Geometry(geometry) => {
            if geometry.target == hoisted.target {
                if geometry.start.is_some() {
                    return Ok(PassRelation::Dependent);
                }
                for batch in &plan.batches[geometry.batches.clone()] {
                    for op in &plan.ops[batch.ops.clone()] {
                        if let Some(written) = op
                            .visible_bounds()
                            .and_then(|bounds| bounds.intersect(geometry.scissor))
                            && written.covered_pixels().overlaps(hoisted.read)
                        {
                            return Ok(PassRelation::Dependent);
                        }
                        if let Some(read) =
                            op_destination_read_bounds(op, geometry.scissor, extent)?
                            && read.overlaps(hoisted.written)
                        {
                            return Ok(PassRelation::Dependent);
                        }
                    }
                }
                return Ok(PassRelation::Independent);
            }
            if geometry.start == Some(TargetStart::CopyOf(hoisted.target))
                && geometry.scissor.covered_pixels().overlaps(hoisted.written)
            {
                return Ok(PassRelation::Dependent);
            }
            if reads_through_fades(&geometry.enclosing, hoisted.target) {
                for batch in &plan.batches[geometry.batches.clone()] {
                    for op in &plan.ops[batch.ops.clone()] {
                        if let Some(read) =
                            op_destination_read_bounds(op, geometry.scissor, extent)?
                            && read.overlaps(hoisted.written)
                        {
                            return Ok(PassRelation::Dependent);
                        }
                    }
                }
            }
            Ok(PassRelation::Independent)
        }
        PassKind::BackdropBlur(other) => {
            if other.target == hoisted.target {
                if other.written.covered_pixels().overlaps(hoisted.read)
                    || other
                        .read_area(extent)?
                        .covered_pixels()
                        .overlaps(hoisted.written)
                {
                    return Ok(PassRelation::Dependent);
                }
                return Ok(PassRelation::Independent);
            }
            if reads_through_fades(&other.enclosing, hoisted.target)
                && other
                    .read_area(extent)?
                    .covered_pixels()
                    .overlaps(hoisted.written)
            {
                return Ok(PassRelation::Dependent);
            }
            Ok(PassRelation::Independent)
        }
        PassKind::CompositeTarget(composite) => {
            if composite.destination == hoisted.target
                && composite.bounds.covered_pixels().overlaps(hoisted.read)
            {
                return Ok(PassRelation::Dependent);
            }
            Ok(PassRelation::Independent)
        }
    }
}

fn can_merge_geometry(left: &GeometryPass, right: &GeometryPass) -> bool {
    left.target == right.target
        && left.enclosing == right.enclosing
        && left.timed == right.timed
        && left.scissor == right.scissor
        && right.start.is_none()
        && left.batches.end == right.batches.start
}

fn coalesce_geometry_passes(passes: &mut Vec<PassKind>, first_pass: usize) {
    if passes.len() <= first_pass + 1 {
        return;
    }
    let tail: Vec<PassKind> = passes.drain(first_pass..).collect();
    for pass in tail {
        let has_prev = passes.len() > first_pass;
        if has_prev
            && let (Some(PassKind::Geometry(left)), PassKind::Geometry(right)) =
                (passes.last_mut(), &pass)
            && can_merge_geometry(left, right)
        {
            left.batches.end = right.batches.end;
            continue;
        }
        passes.push(pass);
    }
}

pub(super) fn hoist_disjoint_backdrops(
    plan: &mut ExecutionPlan,
    first_pass: usize,
    target: WorkingTargetId,
) -> Result<(), DrawError> {
    let extent = plan.extent;
    let pass_count = plan.passes.len();
    for index in first_pass..pass_count {
        let (read, written, timed, enclosing) = match &plan.passes[index] {
            PassKind::BackdropBlur(backdrop) if backdrop.target == target => (
                backdrop.read_area(extent)?.covered_pixels(),
                backdrop.written.covered_pixels(),
                backdrop.timed.clone(),
                backdrop.enclosing.clone(),
            ),
            _ => continue,
        };
        let hoisted = HoistedBackdrop {
            target,
            timed: &timed,
            read,
            written,
        };
        let mut insert_at = None;
        for earlier in (first_pass..index).rev() {
            let matches_anchor = matches!(
                &plan.passes[earlier],
                PassKind::BackdropBlur(anchor)
                    if anchor.target == target
                        && anchor.timed == timed
                        && anchor.enclosing == enclosing
            );
            if matches_anchor {
                insert_at = Some(earlier + 1);
            }
            if pass_relation(plan, &plan.passes[earlier], &hoisted)? == PassRelation::Dependent {
                break;
            }
        }
        if let Some(slot) = insert_at
            && slot < index
        {
            plan.passes[slot..=index].rotate_right(1);
        }
    }
    coalesce_geometry_passes(&mut plan.passes, first_pass);
    Ok(())
}
