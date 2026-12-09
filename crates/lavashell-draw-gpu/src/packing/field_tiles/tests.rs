// SPDX-License-Identifier: GPL-3.0-only
use super::{
    BLENDED_MEMBER_COUNT, FIELD_TILE_PIXELS, FieldNode, FieldTiles, bin_members_into_tiles,
};
use lavashell_draw::{
    AffineTransform, DrawError, FieldArea, FieldMember, FramePlanner, FrameSession, LoweredMember,
    NonNegativeScalar, Paint, PassKind, PixelExtent, PixelRect, PrimitiveShape, ReachBox,
    RoundedBox, RoundedRect, UnionField, WorkingColor,
};
use lavashell_draw_shaders::tiles::FIELD_TILE_LEVELS;
use std::sync::Arc;

fn sharp_member([min_x, min_y, max_x, max_y]: [f64; 4]) -> Result<FieldMember, DrawError> {
    let rect = PixelRect::from_edges(min_x, min_y, max_x, max_y)?;
    Ok(FieldMember::Rounded(RoundedBox::of(&RoundedRect::sharp(
        rect,
    ))?))
}

fn reaches_of(
    first: [f64; 4],
    rest: &[[f64; 4]],
    spacing: f64,
) -> Result<Vec<ReachBox>, DrawError> {
    let field = Arc::new(UnionField::new(
        sharp_member(first)?,
        rest.iter()
            .map(|&edges| sharp_member(edges))
            .collect::<Result<_, _>>()?,
        NonNegativeScalar::new(spacing)?,
    )?);
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(64, 64)?);
    let turn = AffineTransform::rotation(0.3)?;
    let paint = Paint::solid(WorkingColor::from_srgb_u8(255, 255, 255, 255));
    draft.draw(|leaf| {
        leaf.transformed(turn, |turned| {
            turned.fill_field(field, FieldArea::INSIDE, paint);
        });
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let ops = (plan.passes().iter())
        .filter_map(|pass| match pass {
            PassKind::Geometry(geometry) => Some(geometry),
            PassKind::BackdropBlur(_) | PassKind::CompositeTarget(_) => None,
        })
        .flat_map(|geometry| plan.batches_of(geometry))
        .flat_map(|batch| plan.ops_of(batch));
    Ok(ops
        .filter_map(|op| match op.shape() {
            PrimitiveShape::Field(shape) => Some(shape.members().iter().map(LoweredMember::reach)),
            _ => None,
        })
        .flatten()
        .collect())
}

fn leaf_at(tiles: &FieldTiles, pixel: [f64; 2]) -> Option<&[u32]> {
    let side = f64::from(FIELD_TILE_PIXELS);
    let cell = [pixel[0] - tiles.origin[0], pixel[1] - tiles.origin[1]];
    let tile = cell.map(|at| (at / side).floor());
    let in_tile = [cell[0] - tile[0] * side, cell[1] - tile[1] * side];
    let column = usize::try_from(lavashell_draw::whole_number_at_or_below(tile[0], u32::MAX)?)
        .ok()
        .filter(|column| *column < tiles.columns)?;
    let row = usize::try_from(lavashell_draw::whole_number_at_or_below(tile[1], u32::MAX)?)
        .ok()
        .filter(|row| *row < tiles.rows)?;
    let mut node = tiles.tiles.get(row * tiles.columns + column)?;
    let mut half = side / 2.0;
    for _ in 0..FIELD_TILE_LEVELS {
        if let FieldNode::Split(children) = node {
            let right = usize::from(in_tile[0] % (2.0 * half) >= half);
            let down = usize::from(in_tile[1] % (2.0 * half) >= half);
            node = &children[2 * down + right];
        }
        half /= 2.0;
    }
    match node {
        FieldNode::Leaf(members) => Some(members),
        FieldNode::Split(_) => None,
    }
}

#[test]
fn every_pixel_finds_a_leaf_telling_its_reaching_members_apart() -> Result<(), DrawError> {
    let reaches = reaches_of(
        [0.0, 0.0, 20.0, 12.0],
        &[
            [18.0, 4.0, 40.0, 30.0],
            [5.0, 25.0, 9.0, 29.0],
            [30.0, -6.0, 33.0, 50.0],
            [-3.0, 33.0, 44.0, 36.5],
        ],
        1.5,
    )?;
    let queried = PixelRect::from_edges(-24.0, -20.0, 70.0, 64.0)?;
    let tiles = bin_members_into_tiles((0..).zip(reaches.iter().copied()), Some(queried));
    let mut tested = 0;
    let mut blended_throughout = 0;
    for y in -24..68 {
        for x in -28..74 {
            let pixel = [f64::from(x), f64::from(y)];
            let reaching: Vec<u32> = (0..)
                .zip(&reaches)
                .filter(|(_, reach)| reach.reaches_pixel(pixel))
                .map(|(member, _)| member)
                .collect();
            let covered = queried.covered_pixels();
            let inside = (covered.min_x()..covered.max_x()).contains(&pixel[0])
                && (covered.min_y()..covered.max_y()).contains(&pixel[1]);
            let Some(leaf) = leaf_at(&tiles, pixel) else {
                assert!(!inside || reaching.is_empty(), "{pixel:?}");
                continue;
            };
            assert!(
                reaching.iter().all(|member| leaf.contains(member)),
                "{pixel:?}"
            );
            if leaf.len() <= BLENDED_MEMBER_COUNT {
                tested += 1;
                let found: Vec<u32> = (leaf.iter().copied())
                    .filter(|&member| {
                        (usize::try_from(member).ok())
                            .and_then(|member| reaches.get(member))
                            .is_some_and(|reach| reach.reaches_pixel(pixel))
                    })
                    .collect();
                assert_eq!(found, reaching, "{pixel:?}");
            } else {
                blended_throughout += 1;
                assert!(reaching.len() >= BLENDED_MEMBER_COUNT, "{pixel:?}");
            }
        }
    }
    assert!(tested > 0 && blended_throughout > 0);
    Ok(())
}
