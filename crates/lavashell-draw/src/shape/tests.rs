// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::{AffineTransform, RoundedRect};
use crate::placement::Placement;
use std::collections::{HashMap, HashSet};

fn sharp_clip(shapes: &mut ShapeArena, edges: [f64; 4]) -> Result<Option<ClipStack>, DrawError> {
    let [min_x, min_y, max_x, max_y] = edges;
    let rect = RoundedRect::sharp(PixelRect::from_edges(min_x, min_y, max_x, max_y)?);
    Ok(shapes.clip_within(
        None,
        RoundedRectShape::new(rect, AffineTransform::IDENTITY)?,
    ))
}

#[test]
fn sharp_clips_at_one_place_in_the_arena_differ_by_their_bounds() -> Result<(), DrawError> {
    let mut shapes = ShapeArena::default();
    let left = sharp_clip(&mut shapes, [0.0, 0.0, 8.0, 8.0])?;
    let right = sharp_clip(&mut shapes, [8.0, 0.0, 16.0, 8.0])?;
    let left_again = sharp_clip(&mut shapes, [0.0, 0.0, 8.0, 8.0])?;
    assert!(left.is_some_and(|clip| shapes.clip_shapes(clip).is_empty()));
    assert_ne!(left, right);
    assert_eq!(left, left_again);
    let clips: HashMap<_, _> = [(left, "left"), (right, "right")].into_iter().collect();
    assert_eq!(clips.get(&left_again), Some(&"left"));
    assert_eq!(clips.get(&right), Some(&"right"));
    Ok(())
}

#[test]
fn leaves_placed_at_one_offset_under_different_sharp_clips_take_distinct_placements()
-> Result<(), DrawError> {
    let mut shapes = ShapeArena::default();
    let clips = [
        sharp_clip(&mut shapes, [0.0, 0.0, 8.0, 8.0])?,
        sharp_clip(&mut shapes, [8.0, 0.0, 16.0, 8.0])?,
    ];
    let placements: HashSet<_> = (clips.into_iter())
        .map(|clip| Ok(Placement::of_leaf(AffineTransform::IDENTITY, clip)?.0))
        .collect::<Result<_, DrawError>>()?;
    assert_eq!(placements.len(), 2);
    Ok(())
}
