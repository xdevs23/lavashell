// SPDX-License-Identifier: GPL-3.0-only
use super::{ExecutionPlan, FramePlanner, OpenedGroup, PassKind, TargetStart, WorkingTargetId};
use crate::DrawError;
use crate::blur::{BlurEdgeMode, BlurPyramidPlan};
use crate::color::WorkingColor;
use crate::geometry::{PixelExtent, PixelRect, RoundedRect};
use crate::paint::Paint;
use crate::primitive::PrimitiveOp;
use crate::scalar::PositiveScalar;
use crate::scene::{BackdropBlur, FrameSession, LeafDraft};
use crate::timing::TimingLabel;

const MEASURED: TimingLabel = TimingLabel::numbered(7);

#[derive(Debug, PartialEq)]
enum LabelledPass {
    Geometry {
        start: Option<TargetStart>,
        enclosing: Vec<OpenedGroup>,
        ops: Vec<PrimitiveOp>,
    },
    BackdropBlur {
        enclosing: Vec<OpenedGroup>,
        plan: BlurPyramidPlan,
        written: PixelRect,
    },
    CompositeTarget,
}

fn sharp(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Result<RoundedRect, DrawError> {
    Ok(RoundedRect::sharp(PixelRect::from_edges(
        min_x, min_y, max_x, max_y,
    )?))
}

fn solid(red: u8, green: u8, blue: u8) -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(red, green, blue, 255))
}

fn plan_of(build: impl FnOnce(&mut LeafDraft)) -> Result<ExecutionPlan, DrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(64, 64)?);
    draft.draw(build);
    FramePlanner::default().plan(draft.finish_borrowed())
}

fn labelled_passes(plan: &ExecutionPlan) -> Vec<LabelledPass> {
    (plan.passes().iter())
        .filter(|pass| pass.timing_labels().contains(&MEASURED))
        .map(|pass| match pass {
            PassKind::Geometry(geometry) => LabelledPass::Geometry {
                start: geometry.start(),
                enclosing: geometry.enclosing_groups().to_vec(),
                ops: (plan.batches_of(geometry).iter())
                    .flat_map(|batch| plan.ops_of(batch))
                    .cloned()
                    .collect(),
            },
            PassKind::BackdropBlur(backdrop) => LabelledPass::BackdropBlur {
                enclosing: backdrop.enclosing_groups().to_vec(),
                plan: backdrop.plan(),
                written: backdrop.written(),
            },
            PassKind::CompositeTarget(_) => LabelledPass::CompositeTarget,
        })
        .collect()
}

fn measured_in(
    wrap: impl FnOnce(&mut LeafDraft, &dyn Fn(&mut LeafDraft)),
) -> Result<ExecutionPlan, DrawError> {
    let background = sharp(0.0, 0.0, 64.0, 64.0)?;
    let card = sharp(20.0, 20.0, 44.0, 44.0)?;
    let blur = BackdropBlur {
        region: sharp(16.0, 16.0, 40.0, 40.0)?,
        sigma: PositiveScalar::new(3.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    plan_of(|leaf| {
        leaf.fill_rounded_rect(background, solid(200, 200, 220));
        wrap(leaf, &|inside| {
            inside.timed(MEASURED, |timed| {
                timed.fill_rounded_rect(card, solid(30, 160, 90));
                timed.backdrop_blur(blur);
            });
        });
    })
}

#[test]
fn a_discarded_scope_lowers_under_its_label_into_the_passes_its_contents_take_on_the_target()
-> Result<(), DrawError> {
    let direct = measured_in(|leaf, draw| draw(leaf))?;
    let discarded = measured_in(|leaf, draw| leaf.discarded(|scratch| draw(scratch)))?;
    let expected = labelled_passes(&direct);
    assert!(
        matches!(
            expected[..],
            [
                LabelledPass::Geometry { start: None, .. },
                LabelledPass::BackdropBlur { .. }
            ]
        ),
        "{expected:?}"
    );
    assert_eq!(labelled_passes(&discarded), expected);
    Ok(())
}

#[test]
fn a_discarded_scope_draws_into_a_copy_of_its_target_and_never_composites_back()
-> Result<(), DrawError> {
    let plan = measured_in(|leaf, draw| leaf.discarded(|scratch| draw(scratch)))?;
    let scratch = WorkingTargetId::ROOT.nested();
    let copies: Vec<_> = (plan.passes().iter())
        .filter_map(|pass| match pass {
            PassKind::Geometry(geometry) => geometry
                .start()
                .filter(|start| *start == TargetStart::CopyOf(WorkingTargetId::ROOT))
                .map(|_| (geometry.target(), pass.timing_labels().to_vec())),
            PassKind::BackdropBlur(_) | PassKind::CompositeTarget(_) => None,
        })
        .collect();
    assert_eq!(copies, [(scratch, Vec::new())]);
    assert!(
        (plan.passes().iter()).all(|pass| !matches!(pass, PassKind::CompositeTarget(_))),
        "{:?}",
        plan.passes()
    );
    Ok(())
}
