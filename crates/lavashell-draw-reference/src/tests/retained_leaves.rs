// SPDX-License-Identifier: GPL-3.0-only
use super::{ReferenceTestFailure, root_image, rounded};
use crate::{ReferenceBackend, ReferencePrecision};
use lavashell_draw::{
    AffineTransform, BackdropBlur, BlurEdgeMode, CanvasBackend, CornerRadii, DrawError, FillRule,
    FramePlanner, FrameSession, GradientExtend, GradientKind, GradientSpec, GradientStop,
    GradientStops, Group, HostTarget, InterpolationSpace, LeafDraft, OutputColorSpace, Paint,
    PathCommand, PathContour, PathData, PixelExtent, PositiveScalar, ReadbackRequest, RetainedLeaf,
    RoundedRect, RoundedShadow, ShadowInterior, UnitInterval, VectorPoint, WorkingColor,
    WorkingImage,
};
use std::sync::Arc;

const SAME_AREA_AT_ANOTHER_ORIGIN: f64 = 1e-9;

struct Cards {
    card: RoundedRect,
    gradient: Paint,
    ink: Paint,
    translucent: Group,
    inner_clip: RoundedRect,
    turn: AffineTransform,
    star: Arc<PathData>,
    frosted: BackdropBlur,
    ring: (RoundedRect, RoundedRect),
    shadow: RoundedShadow,
    badge_at: AffineTransform,
    placed_at: AffineTransform,
    clip_around: RoundedRect,
}

impl Cards {
    fn new() -> Result<Self, DrawError> {
        let stops = GradientStops::new(
            GradientStop::new(
                UnitInterval::ZERO,
                WorkingColor::from_srgb_u8(250, 90, 40, 255),
            ),
            vec![GradientStop::new(
                UnitInterval::ONE,
                WorkingColor::from_srgb_u8(40, 120, 240, 255),
            )],
        )?;
        let gradient = GradientSpec::new(
            GradientKind::Linear {
                start: VectorPoint::new(0.0, 0.0)?,
                end: VectorPoint::new(30.0, 24.0)?,
            },
            stops,
            GradientExtend::Clamp,
            InterpolationSpace::Oklab,
        )?;
        Ok(Self {
            card: rounded([0.0, 0.0, 30.0, 24.0], CornerRadii::uniform(5.0)?)?,
            gradient: Paint::gradient(Arc::new(gradient)),
            ink: Paint::solid(WorkingColor::from_srgb_u8(30, 60, 200, 210)),
            translucent: Group::with_opacity(UnitInterval::new(0.7)?),
            inner_clip: rounded([2.0, 2.0, 26.0, 20.0], CornerRadii::uniform(6.0)?)?,
            turn: AffineTransform::translation(14.0, 2.0)?
                .concat(AffineTransform::rotation(0.6)?)?,
            star: Arc::new(PathData::from_contours(vec![PathContour::new(vec![
                PathCommand::MoveTo(VectorPoint::new(0.0, 12.0)?),
                PathCommand::LineTo(VectorPoint::new(16.0, 4.0)?),
                PathCommand::QuadTo(VectorPoint::new(20.0, 18.0)?, VectorPoint::new(4.0, 6.0)?),
                PathCommand::LineTo(VectorPoint::new(12.0, 18.0)?),
                PathCommand::Close,
            ])])),
            frosted: BackdropBlur {
                region: rounded([4.0, 10.0, 22.0, 22.0], CornerRadii::uniform(3.0)?)?,
                sigma: PositiveScalar::new(2.0)?,
                edge_mode: BlurEdgeMode::Clamp,
                tint: Some(WorkingColor::from_srgb_u8(255, 255, 255, 50)),
            },
            ring: (
                rounded([0.0, 0.0, 12.0, 10.0], CornerRadii::uniform(4.0)?)?,
                rounded([3.0, 3.0, 9.0, 7.0], CornerRadii::uniform(2.0)?)?,
            ),
            shadow: RoundedShadow {
                caster: rounded([1.0, 1.0, 11.0, 9.0], CornerRadii::uniform(3.0)?)?,
                sigma: PositiveScalar::new(1.5)?,
                color: WorkingColor::from_srgb_u8(0, 0, 0, 150),
                interior: ShadowInterior::Cut,
            },
            badge_at: AffineTransform::translation(17.5, 12.25)?,
            placed_at: AffineTransform::translation(6.375, 4.625)?
                .concat(AffineTransform::rotation(0.2)?)?,
            clip_around: rounded([3.0, 2.5, 44.5, 37.0], CornerRadii::uniform(9.0)?)?,
        })
    }

    fn draw_badge(&self, leaf: &mut LeafDraft) {
        leaf.rounded_shadow(self.shadow);
        leaf.fill_band(self.ring.0, self.ring.1, self.ink.clone());
    }

    fn draw_card(&self, leaf: &mut LeafDraft, badge: impl FnOnce(&mut LeafDraft)) {
        leaf.fill_rounded_rect(self.card, self.gradient.clone());
        leaf.grouped(self.translucent.clone(), |group| {
            group.clipped(self.inner_clip, |clipped| {
                clipped.transformed(self.turn, |turned| {
                    turned.fill_path(Arc::clone(&self.star), FillRule::EvenOdd, self.ink.clone());
                });
            });
            group.fill_rounded_rect(self.ring.1, self.ink.clone());
        });
        leaf.backdrop_blur(self.frosted);
        leaf.transformed(self.badge_at, badge);
    }
}

fn planned_and_direct(
    session: &mut FrameSession,
    cards: &Cards,
    card: impl FnOnce(&mut LeafDraft),
) -> Result<[WorkingImage; 2], ReferenceTestFailure> {
    let extent = PixelExtent::new(48, 40)?;
    let stripe = rounded([0.0, 10.0, 48.0, 22.0], CornerRadii::uniform(0.0)?)?;
    let mut draft = session.begin(extent);
    draft.clear(WorkingColor::from_srgb_u8(20, 24, 30, 255));
    draft.draw(|frame| {
        frame.fill_rounded_rect(stripe, cards.ink.clone());
        frame.clipped(cards.clip_around, |clipped| {
            clipped.transformed(cards.placed_at, card);
        });
    });
    let scene = draft.finish_borrowed();
    let plan = FramePlanner::default().plan(scene)?;
    let mut planned = ReferenceBackend::new(ReferencePrecision::ExactF64);
    let mut target = HostTarget::new(extent, OutputColorSpace::WorkingRgba16F);
    let _planned_frame = planned.execute_plan(&mut target, &plan, ReadbackRequest::None)?;
    let mut oracle = ReferenceBackend::new(ReferencePrecision::ExactF64);
    let mut target = HostTarget::new(extent, OutputColorSpace::WorkingRgba16F);
    let _oracle_frame = oracle.evaluate_direct_oracle(&mut target, scene, ReadbackRequest::None)?;
    Ok([root_image(&planned)?.clone(), root_image(&oracle)?.clone()])
}

fn retained_card(
    session: &mut FrameSession,
    cards: &Cards,
) -> Result<[WorkingImage; 2], ReferenceTestFailure> {
    let badge = RetainedLeaf::record(|leaf| cards.draw_badge(leaf))?;
    let card = RetainedLeaf::record(|leaf| {
        cards.draw_card(leaf, |inner| inner.place_retained(&badge));
    })?;
    planned_and_direct(session, cards, |placed| placed.place_retained(&card))
}

#[test]
fn a_plan_draws_nested_retained_leaves_under_a_rounded_clip_like_the_direct_walk()
-> Result<(), ReferenceTestFailure> {
    let cards = Cards::new()?;
    let [planned, direct] = retained_card(&mut FrameSession::default(), &cards)?;
    assert_eq!(planned, direct);
    Ok(())
}

#[test]
fn a_retained_leaf_draws_the_pixels_its_commands_draw_in_place() -> Result<(), ReferenceTestFailure>
{
    let cards = Cards::new()?;
    let mut session = FrameSession::default();
    let [placed, _direct] = retained_card(&mut session, &cards)?;
    let [inline, _direct] = planned_and_direct(&mut session, &cards, |card| {
        cards.draw_card(card, |inner| cards.draw_badge(inner));
    })?;
    for y in 0..placed.extent().height() {
        for x in 0..placed.extent().width() {
            let (placed, inline) = (placed.pixel(x, y), inline.pixel(x, y));
            assert!(
                (placed.channels().iter().zip(inline.channels()))
                    .all(|(placed, inline)| (placed - inline).abs() <= SAME_AREA_AT_ANOTHER_ORIGIN),
                "({x}, {y}): {placed:?} placed, {inline:?} inline"
            );
        }
    }
    Ok(())
}
