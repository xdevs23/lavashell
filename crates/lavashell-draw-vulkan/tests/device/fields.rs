// SPDX-License-Identifier: GPL-3.0-only
use super::parity::solid;
use super::{
    PARITY_SPACE, VulkanTestFailure, draw_planned, parity_with_reference, record, rounded,
    with_test_device,
};
use lavashell_draw::{
    AffineTransform, Clip, ClipShape, ClipSide, ContourField, DrawError, FieldArea, FieldBand,
    FieldMember, FiniteScalar, FrameSession, Group, LeafDraft, NonNegativeScalar, Paint,
    PixelExtent, RoundedBox, UnionField, UnitInterval, VectorPoint, WorkingImage,
};
use std::sync::Arc;

fn member(edges: [f64; 4], radius: f64) -> Result<FieldMember, DrawError> {
    Ok(FieldMember::Rounded(RoundedBox::of(&rounded(
        edges, radius,
    )?)?))
}

fn hollow(outer: [f64; 4], hole: [f64; 4], radius: f64) -> Result<FieldMember, DrawError> {
    Ok(FieldMember::Hollow {
        outer: RoundedBox::of(&rounded(outer, radius)?)?,
        hole: RoundedBox::of(&rounded(hole, radius / 2.0)?)?,
    })
}

fn triangle(corners: [[f64; 2]; 3]) -> Result<FieldMember, DrawError> {
    let points = corners
        .map(|[x, y]| VectorPoint::new(x, y))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    Ok(FieldMember::Contour(ContourField::new(&points)))
}

fn union_of(
    first: FieldMember,
    rest: Vec<FieldMember>,
    spacing: f64,
) -> Result<Arc<UnionField>, DrawError> {
    Ok(Arc::new(UnionField::new(
        first,
        rest,
        NonNegativeScalar::new(spacing)?,
    )?))
}

fn below(level: f64) -> Result<FieldArea, DrawError> {
    Ok(FieldArea::Below(FiniteScalar::new(level)?))
}

fn between(inner: f64, outer: f64) -> Result<FieldArea, DrawError> {
    Ok(FieldArea::Between(FieldBand::new(
        FiniteScalar::new(inner)?,
        FiniteScalar::new(outer)?,
    )?))
}

fn fused_cards() -> Result<Arc<UnionField>, DrawError> {
    union_of(
        member([4.0, 6.0, 26.0, 30.0], 7.0)?,
        vec![
            member([29.5, 10.0, 52.0, 34.0], 5.0)?,
            member([12.0, 33.0, 46.0, 41.0], 4.0)?,
        ],
        6.0,
    )
}

fn parity_of(
    name: &str,
    extent: PixelExtent,
    draw: impl FnOnce(&mut LeafDraft),
) -> Result<(), VulkanTestFailure> {
    let mut session = FrameSession::default();
    let scene = record(&mut session, extent, |draft| draft.draw(draw));
    parity_with_reference(scene)?.assert_within_bounds(name);
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_union_fills_spreads_and_bands() -> Result<(), VulkanTestFailure> {
    let field = fused_cards()?;
    let areas = [
        ("fill", FieldArea::INSIDE),
        ("spread", below(3.5)?),
        ("inset", below(-2.25)?),
        ("inside band", between(-2.0, 0.0)?),
        ("centred band", between(-1.25, 1.25)?),
        ("hairline band", between(-0.2, 0.15)?),
    ];
    for (name, area) in areas {
        let field = Arc::clone(&field);
        parity_of(name, PixelExtent::new(64, 56)?, |leaf| {
            leaf.fill_field(field, area, solid(240, 190, 90, 230));
        })?;
    }
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_scaled_and_rotated_unions() -> Result<(), VulkanTestFailure> {
    let field = fused_cards()?;
    let transforms = [
        AffineTransform::translation(3.25, 1.75)?.concat(AffineTransform::scale(1.4, 0.8)?)?,
        AffineTransform::translation(30.0, -6.0)?.concat(AffineTransform::rotation(0.6)?)?,
        AffineTransform::new([1.1, 0.15, -0.3, 0.9, 8.0, 4.0])?,
    ];
    for transform in transforms {
        for area in [FieldArea::INSIDE, between(-1.5, 0.5)?] {
            let field = Arc::clone(&field);
            parity_of("transformed", PixelExtent::new(80, 72)?, |leaf| {
                leaf.transformed(transform, |turned| {
                    turned.fill_field(field, area, solid(90, 180, 240, 255));
                });
            })?;
        }
    }
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_pills_fused_gaps_hollows_and_contours()
-> Result<(), VulkanTestFailure> {
    let pills = union_of(
        member([4.0, 4.0, 40.0, 14.0], 5.0)?,
        vec![member([42.5, 4.0, 60.0, 14.0], 5.0)?],
        4.0,
    )?;
    let hollows = union_of(
        hollow([4.0, 18.0, 30.0, 44.0], [10.0, 24.0, 24.0, 38.0], 8.0)?,
        vec![hollow(
            [28.0, 20.0, 58.0, 50.0],
            [36.0, 28.0, 50.0, 42.0],
            6.0,
        )?],
        5.0,
    )?;
    let contours = union_of(
        triangle([[6.0, 52.0], [30.0, 54.0], [10.0, 76.0]])?,
        vec![
            member([26.0, 58.0, 44.0, 74.0], 3.0)?,
            triangle([[46.0, 54.0], [60.0, 76.0], [40.0, 72.0]])?,
        ],
        5.0,
    )?;
    for area in [FieldArea::INSIDE, below(2.0)?, between(-1.0, 1.0)?] {
        let (pills, hollows, contours) = (
            Arc::clone(&pills),
            Arc::clone(&hollows),
            Arc::clone(&contours),
        );
        parity_of(
            "pills, hollows and contours",
            PixelExtent::new(64, 80)?,
            |leaf| {
                leaf.fill_field(pills, area, solid(240, 120, 90, 255));
                leaf.fill_field(hollows, area, solid(120, 220, 140, 200));
                leaf.fill_field(contours, area, solid(140, 160, 250, 230));
            },
        )?;
    }
    Ok(())
}

fn drawn_working(
    extent: PixelExtent,
    draw: impl FnOnce(&mut LeafDraft),
) -> Result<WorkingImage, VulkanTestFailure> {
    let mut session = FrameSession::default();
    let scene = record(&mut session, extent, |draft| draft.draw(draw));
    with_test_device(|test_device| {
        let (_plan, drawn) = draw_planned(test_device, scene, PARITY_SPACE)?;
        Ok(drawn.working)
    })
}

#[test]
fn vulkan_fills_a_lone_member_exactly_like_its_rounded_rect() -> Result<(), VulkanTestFailure> {
    let card = rounded([5.3, 4.6, 41.2, 33.9], 9.0)?;
    let field = union_of(
        FieldMember::Rounded(RoundedBox::of(&card)?),
        Vec::new(),
        3.0,
    )?;
    let turn = AffineTransform::translation(20.0, 2.0)?.concat(AffineTransform::rotation(0.3)?)?;
    let paint: Paint = solid(200, 220, 120, 210);
    let extent = PixelExtent::new(56, 56)?;
    let by_field = drawn_working(extent, |leaf| {
        leaf.transformed(turn, |turned| {
            turned.fill_field(field, FieldArea::INSIDE, paint.clone());
        });
    })?;
    let by_rect = drawn_working(extent, |leaf| {
        leaf.transformed(turn, |turned| {
            turned.fill_rounded_rect(card, paint.clone());
        });
    })?;
    assert_eq!(by_field, by_rect);
    Ok(())
}

fn field_clip(field: &Arc<UnionField>, side: ClipSide) -> Clip {
    Clip {
        shape: ClipShape::Field(Arc::clone(field)),
        side,
    }
}

#[test]
fn vulkan_matches_reference_inside_and_outside_union_clips() -> Result<(), VulkanTestFailure> {
    let field = fused_cards()?;
    let card = rounded([2.5, 3.25, 58.75, 50.5], 5.0)?;
    let turn = AffineTransform::translation(6.0, -3.0)?.concat(AffineTransform::rotation(0.25)?)?;
    let half = Group::with_opacity(UnitInterval::new(0.5)?);
    for side in ClipSide::ALL {
        parity_of(
            &format!("{side:?} union clip"),
            PixelExtent::new(64, 56)?,
            |leaf| {
                leaf.clipped(field_clip(&field, side), |clipped| {
                    clipped.fill_rounded_rect(card, solid(240, 190, 90, 230));
                });
            },
        )?;
        parity_of(
            &format!("turned {side:?} union clip"),
            PixelExtent::new(64, 56)?,
            |leaf| {
                leaf.transformed(turn, |turned| {
                    turned.clipped(field_clip(&field, side), |clipped| {
                        clipped.fill_rounded_rect(card, solid(90, 180, 240, 255));
                        clipped.grouped(half.clone(), |group| {
                            group.fill_rounded_rect(card, solid(240, 90, 60, 255));
                        });
                    });
                });
            },
        )?;
    }
    Ok(())
}

#[test]
fn vulkan_matches_reference_inside_nested_union_clips() -> Result<(), VulkanTestFailure> {
    let cards = fused_cards()?;
    let pills = union_of(
        member([0.0, 14.0, 34.0, 26.0], 6.0)?,
        vec![member([36.5, 18.0, 64.0, 30.0], 6.0)?],
        5.0,
    )?;
    let card = rounded([1.5, 2.25, 62.5, 54.75], 3.0)?;
    let band = between(-1.5, 1.5)?;
    for (outer, inner) in [
        (ClipSide::Inside, ClipSide::Inside),
        (ClipSide::Inside, ClipSide::Outside),
        (ClipSide::Outside, ClipSide::Inside),
    ] {
        let fill = Arc::clone(&pills);
        parity_of(
            &format!("{outer:?} {inner:?} nested"),
            PixelExtent::new(64, 56)?,
            |leaf| {
                leaf.clipped(field_clip(&cards, outer), |clipped| {
                    clipped.clipped(field_clip(&pills, inner), |nested| {
                        nested.fill_rounded_rect(card, solid(240, 120, 90, 255));
                    });
                    clipped.fill_field(fill, band, solid(90, 220, 140, 200));
                });
            },
        )?;
    }
    Ok(())
}
