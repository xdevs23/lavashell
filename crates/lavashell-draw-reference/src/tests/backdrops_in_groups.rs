// SPDX-License-Identifier: GPL-3.0-only
use super::{ReferenceTestFailure, root_image, rounded};
use crate::{ReferenceBackend, ReferencePrecision};
use lavashell_draw::{
    BackdropBlur, BlendMode, BlurEdgeMode, CanvasBackend, CornerRadii, FramePlanner, FrameSession,
    Group, HostTarget, LeafDraft, OutputColorSpace, Paint, PixelExtent, PositiveScalar,
    ReadbackRequest, RoundedRect, UnitInterval, WorkingColor, WorkingImage, WorkingPixel,
};

const SAME_MIX_IN_ANOTHER_ORDER: f64 = 1e-12;
const OPAQUE: u8 = 255;
const TRANSLUCENT: u8 = 96;

fn backdrop() -> Result<BackdropBlur, ReferenceTestFailure> {
    Ok(BackdropBlur {
        region: rounded([4.0, 4.0, 28.0, 28.0], CornerRadii::uniform(4.0)?)?,
        sigma: PositiveScalar::new(3.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    })
}

fn card() -> Result<(RoundedRect, Paint), ReferenceTestFailure> {
    Ok((
        rounded([8.0, 8.0, 20.0, 24.0], CornerRadii::uniform(0.0)?)?,
        Paint::solid(WorkingColor::from_srgb_u8(40, 200, 90, 255)),
    ))
}

pub(super) fn card_then_backdrop() -> Result<impl Fn(&mut LeafDraft), ReferenceTestFailure> {
    let ((card, paint), blur) = (card()?, backdrop()?);
    Ok(move |leaf: &mut LeafDraft| {
        leaf.fill_rounded_rect(card, paint.clone());
        leaf.backdrop_blur(blur);
    })
}

pub(super) fn multiplying() -> Group {
    Group {
        blend: BlendMode::Multiply,
        ..Group::with_opacity(UnitInterval::ONE)
    }
}

pub(super) fn painted(
    record: impl FnOnce(&mut LeafDraft),
) -> Result<WorkingImage, ReferenceTestFailure> {
    painted_over(OPAQUE, record)
}

fn painted_over(
    alpha: u8,
    record: impl FnOnce(&mut LeafDraft),
) -> Result<WorkingImage, ReferenceTestFailure> {
    let left = rounded([0.0, 0.0, 16.0, 32.0], CornerRadii::uniform(0.0)?)?;
    painted_on(WorkingColor::from_srgb_u8(30, 90, 200, alpha), |leaf| {
        leaf.fill_rounded_rect(
            left,
            Paint::solid(WorkingColor::from_srgb_u8(240, 200, 40, alpha)),
        );
        record(leaf);
    })
}

fn painted_on(
    background: WorkingColor,
    record: impl FnOnce(&mut LeafDraft),
) -> Result<WorkingImage, ReferenceTestFailure> {
    let extent = PixelExtent::new(32, 32)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.clear(background);
    draft.draw(record);
    let scene = draft.finish_borrowed();
    let plan = FramePlanner::default().plan(scene)?;
    let mut planned = ReferenceBackend::new(ReferencePrecision::ExactF64);
    let mut target = HostTarget::new(extent, OutputColorSpace::WorkingRgba16F);
    let _planned_frame = planned.execute_plan(&mut target, &plan, ReadbackRequest::None)?;
    let mut oracle = ReferenceBackend::new(ReferencePrecision::ExactF64);
    let mut target = HostTarget::new(extent, OutputColorSpace::WorkingRgba16F);
    let _oracle_frame = oracle.evaluate_direct_oracle(&mut target, scene, ReadbackRequest::None)?;
    assert_eq!(root_image(&planned)?, root_image(&oracle)?);
    Ok(root_image(&planned)?.clone())
}

pub(super) fn faded(
    leaf: &mut LeafDraft,
    opacities: &[UnitInterval],
    inside: impl FnOnce(&mut LeafDraft),
) {
    match opacities.split_first() {
        Some((&outermost, inner)) => leaf.grouped(Group::with_opacity(outermost), |group| {
            faded(group, inner, inside);
        }),
        None => inside(leaf),
    }
}

fn assert_mixed(seen: &WorkingImage, from: &WorkingImage, to: &WorkingImage, share: f64) {
    assert_composed(seen, from, to, |from, to| from.lerp(to, share));
}

fn assert_composed(
    seen: &WorkingImage,
    below: &WorkingImage,
    layer: &WorkingImage,
    compose: impl Fn(WorkingPixel, WorkingPixel) -> WorkingPixel,
) {
    for ((seen, below), layer) in seen.pixels().iter().zip(below.pixels()).zip(layer.pixels()) {
        let expected = compose(*below, *layer);
        let close = (seen.channels().into_iter())
            .zip(expected.channels())
            .all(|(seen, expected)| (seen - expected).abs() < SAME_MIX_IN_ANOTHER_ORDER);
        assert!(close, "{seen:?} != {expected:?}");
    }
}

#[test]
fn a_backdrop_in_faded_groups_blurs_what_lies_below_and_fades_with_them()
-> Result<(), ReferenceTestFailure> {
    let plain = painted(|_| {})?;
    let blur = backdrop()?;
    let blurred = painted(|leaf| leaf.backdrop_blur(blur))?;
    for opacities in [vec![0.5], vec![0.8, 0.5]] {
        let opacities = (opacities.into_iter())
            .map(UnitInterval::new)
            .collect::<Result<Vec<_>, _>>()?;
        let blur = backdrop()?;
        let seen = painted(|leaf| faded(leaf, &opacities, |inside| inside.backdrop_blur(blur)))?;
        let faded_by = opacities.iter().map(|opacity| opacity.get()).product();
        assert_mixed(&seen, &plain, &blurred, faded_by);
    }
    Ok(())
}

#[test]
fn a_backdrop_in_a_group_blurs_the_group_content_so_far_over_what_lies_below()
-> Result<(), ReferenceTestFailure> {
    let opacity = UnitInterval::new(0.5)?;
    let (card, paint) = card()?;
    let plain = painted(|_| {})?;
    let (blur, painting) = (backdrop()?, paint.clone());
    let blurred_at_the_root = painted(|leaf| {
        faded(leaf, &[opacity], |group| {
            group.fill_rounded_rect(card, painting);
        });
        leaf.backdrop_blur(blur);
    })?;
    let blur = backdrop()?;
    let seen = painted(|leaf| {
        faded(leaf, &[opacity], |group| {
            group.fill_rounded_rect(card, paint);
            group.backdrop_blur(blur);
        });
    })?;
    assert_mixed(&seen, &plain, &blurred_at_the_root, opacity.get());
    Ok(())
}

#[test]
fn a_backdrop_in_a_blending_group_sees_only_what_the_group_drew() -> Result<(), ReferenceTestFailure>
{
    let inside = card_then_backdrop()?;
    let below = painted_over(TRANSLUCENT, |_| {})?;
    let layer_alone = painted_on(WorkingColor::TRANSPARENT, &inside)?;
    let seen = painted_over(TRANSLUCENT, |leaf| leaf.grouped(multiplying(), &inside))?;
    assert_composed(&seen, &below, &layer_alone, |below, layer| {
        BlendMode::Multiply.apply_full(layer, below)
    });
    Ok(())
}

#[test]
fn a_backdrop_in_a_blurred_group_leaves_what_lies_below_unblurred()
-> Result<(), ReferenceTestFailure> {
    let blurred = Group {
        blur: Some(PositiveScalar::new(2.0)?),
        ..Group::with_opacity(UnitInterval::ONE)
    };
    let blur = backdrop()?;
    let below = painted_over(TRANSLUCENT, |_| {})?;
    let seen = painted_over(TRANSLUCENT, |leaf| {
        leaf.grouped(blurred, |group| group.backdrop_blur(blur));
    })?;
    assert_eq!(seen, below);
    Ok(())
}

#[test]
fn a_fade_around_a_blending_group_with_a_backdrop_stays_isolated()
-> Result<(), ReferenceTestFailure> {
    let half = UnitInterval::new(0.5)?;
    let inside = card_then_backdrop()?;
    let below = painted_over(TRANSLUCENT, |_| {})?;
    let layer_alone = painted_on(WorkingColor::TRANSPARENT, &inside)?;
    let seen = painted_over(TRANSLUCENT, |leaf| {
        faded(leaf, &[half], |fade| fade.grouped(multiplying(), &inside));
    })?;
    assert_composed(&seen, &below, &layer_alone, |below, layer| {
        let multiplied_into_the_fade =
            BlendMode::Multiply.apply_full(layer, WorkingPixel::TRANSPARENT);
        BlendMode::SrcOver.apply_full(multiplied_into_the_fade * half.get(), below)
    });
    Ok(())
}
