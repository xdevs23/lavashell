// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::packing::test_support::{NoExternalImages, SurfacePacker};
use crate::steps::{GeometryRun, Shading, Step};
use lavashell_draw::{
    AffineTransform, BackdropBlur, BlurEdgeMode, Clip, ClipShape, ClipSide, CornerRadii,
    CornerRadius, FramePlanner, FrameSession, GradientExtend, GradientKind, GradientSpec,
    GradientStop, GradientStops, Group, InterpolationSpace, LeafDraft, OutputColorSpace, Paint,
    PixelExtent, PixelRect, PositiveScalar, RetainedLeaf, RoundedRect, UnitInterval, VectorPoint,
    WorkingColor,
};
use lavashell_draw_shaders::{MenuGroup, Partition, ShaderGroup};
use std::sync::Arc;

fn fill_of(radii: CornerRadii, transform: AffineTransform) -> Result<OutlineFill, GpuDrawError> {
    let rect = PixelRect::from_edges(10.25, 20.5, 130.75, 96.125)?;
    let shape = RoundedRectShape::new(RoundedRect::new(rect, radii), transform)?;
    Ok(OutlineRecords::of(&shape)?.fill())
}

fn sharp() -> Result<CornerRadii, DrawError> {
    CornerRadii::uniform(0.0)
}

#[test]
fn a_sharp_rect_under_a_scale_and_a_translation_fills_its_bounds_as_a_sharp_rect()
-> Result<(), GpuDrawError> {
    let placed =
        AffineTransform::translation(7.5, -3.25)?.concat(AffineTransform::scale(1.5, -2.0)?)?;
    for transform in [AffineTransform::IDENTITY, placed] {
        assert_eq!(fill_of(sharp()?, transform)?, OutlineFill::Sharp);
    }
    Ok(())
}

#[test]
fn a_rect_with_one_rounded_corner_keeps_its_rounded_outline() -> Result<(), GpuDrawError> {
    let zero = CornerRadius::elliptical(0.0, 0.0)?;
    let radii = CornerRadii::new(zero, zero, CornerRadius::elliptical(4.0, 2.0)?, zero);
    assert_eq!(
        fill_of(radii, AffineTransform::IDENTITY)?,
        OutlineFill::Rounded
    );
    Ok(())
}

#[test]
fn a_rotated_sharp_rect_keeps_its_rounded_outline() -> Result<(), GpuDrawError> {
    assert_eq!(
        fill_of(sharp()?, AffineTransform::rotation(0.3)?)?,
        OutlineFill::Rounded
    );
    Ok(())
}

#[test]
fn a_single_band_short_of_the_bounds_keeps_the_rounded_outline() {
    let records = OutlineRecords {
        header: CountedRecordHeader {
            bounds: [0.0, 0.0, 8.0, 8.0],
            count: [0, 1, 0, 0],
        },
        pieces: Vec::new(),
        bands: vec![[0.0, 0.5, 8.0, 8.0]],
        inscribed_bands: [None, None],
    };
    assert_eq!(records.fill(), OutlineFill::Rounded);
}

fn solid() -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(200, 120, 60, 255))
}

fn gradient() -> Result<Paint, DrawError> {
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(240, 80, 40, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(40, 120, 240, 255),
        )],
    )?;
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(200.0, 200.0)?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?)))
}

fn rounded_rect(edges: [f64; 4], radius: f64) -> Result<RoundedRect, DrawError> {
    let [left, top, right, bottom] = edges;
    Ok(RoundedRect::new(
        PixelRect::from_edges(left, top, right, bottom)?,
        CornerRadii::uniform(radius)?,
    ))
}

struct PackedScene {
    groups: Vec<ShaderGroup>,
    backdrop_groups: Vec<ShaderGroup>,
    composite_groups: Vec<ShaderGroup>,
    clips: Vec<[u32; 4]>,
    bounds: Vec<[f32; 4]>,
    words: Vec<Words>,
    words_at: usize,
    instance_order_len: usize,
}

impl PackedScene {
    fn word_at(&self, index: u32) -> Option<Words> {
        let index = usize::try_from(index).ok()?;
        self.words.get(index.checked_sub(self.words_at)?).copied()
    }
}

fn pack_scene(
    record: impl FnOnce(&mut LeafDraft) -> Result<(), DrawError>,
) -> Result<PackedScene, GpuDrawError> {
    let extent = PixelExtent::new(256, 256)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    let mut drawn = Ok(());
    draft.draw(|leaf| drawn = record(leaf));
    drawn?;
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let mut packer = SurfacePacker::with_partition(256, Partition::specialized())?;
    packer.pack_plan(
        &plan,
        &NoExternalImages,
        OutputColorSpace::SrgbRgba8.headroom(),
        true,
    )?;
    let groups = (packer.frame.steps.iter())
        .flat_map(|step| match step {
            Step::Geometry { runs, .. } => runs.as_slice(),
            _ => &[],
        })
        .filter_map(|run| match run {
            GeometryRun::Draw(draw) => match draw.shading {
                Shading::Built(_, group) => Some(group),
                _ => None,
            },
            GeometryRun::Program { .. } => None,
        })
        .collect();
    let backdrop_groups = (packer.frame.steps.iter())
        .filter_map(|step| match step {
            Step::Backdrop { run, .. } => match run.shading {
                Shading::Built(_, group) => Some(group),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let composite_groups = (packer.frame.steps.iter())
        .filter_map(|step| match step {
            Step::Composite { run, .. } => match run.shading {
                Shading::Built(_, group) => Some(group),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let clips = (packer.frame.range.instances.iter())
        .map(|record| record.clips)
        .collect();
    let bounds = (packer.frame.range.instances.iter())
        .map(|record| record.clip_bounds)
        .collect();
    let words = packer.frame.range.words.as_slice().to_vec();
    let words_at = packer.frame.range.words.at();
    let instance_order_len = packer.frame.instance_order.len();
    Ok(PackedScene {
        groups,
        backdrop_groups,
        composite_groups,
        clips,
        bounds,
        words,
        words_at,
        instance_order_len,
    })
}

#[test]
fn primitives_strictly_inside_a_rounded_clips_inscribed_band_drop_the_clip()
-> Result<(), GpuDrawError> {
    let card = rounded_rect([10.0, 10.0, 210.0, 150.0], 16.0)?;
    let sharp_inside = RoundedRect::sharp(PixelRect::from_edges(30.0, 30.0, 190.0, 70.0)?);
    let rounded_inside = rounded_rect([30.0, 80.0, 100.0, 120.0], 6.0)?;
    let gradient_inside = rounded_rect([110.0, 80.0, 190.0, 120.0], 6.0)?;
    let shaded = gradient()?;
    let packed = pack_scene(|leaf| {
        leaf.clipped(card, |inside| {
            inside.fill_rounded_rect(sharp_inside, solid());
            inside.fill_rounded_rect(rounded_inside, solid());
            inside.fill_rounded_rect(gradient_inside, shaded);
        });
        Ok(())
    })?;
    assert_eq!(
        packed.groups,
        [
            MenuGroup::Rects.group(),
            MenuGroup::Curves.group(),
            MenuGroup::Gradients.group(),
        ]
    );
    assert_eq!(packed.clips, [[0; 4]; 3]);
    Ok(())
}

#[test]
fn primitives_touching_a_rounded_clips_corner_keep_the_clip() -> Result<(), GpuDrawError> {
    let card = rounded_rect([10.0, 10.0, 210.0, 150.0], 16.0)?;
    let corner_shape = rounded_rect([10.0, 10.0, 80.0, 60.0], 4.0)?;
    let corner_gradient = rounded_rect([120.0, 10.0, 210.0, 60.0], 4.0)?;
    let shaded = gradient()?;
    let packed = pack_scene(|leaf| {
        leaf.clipped(card, |inside| {
            inside.fill_rounded_rect(corner_shape, solid());
            inside.fill_rounded_rect(corner_gradient, shaded);
        });
        Ok(())
    })?;
    assert_eq!(
        packed.groups,
        [
            MenuGroup::Clipped.group(),
            MenuGroup::ClippedGradients.group(),
        ]
    );
    assert_eq!(packed.clips.len(), 2);
    assert!(
        packed
            .clips
            .iter()
            .all(|words| words[1] == 1 && words[2] == 1)
    );
    Ok(())
}

#[test]
fn nested_rounded_clips_strip_only_enclosing_clips_and_reuse_the_filtered_list()
-> Result<(), GpuDrawError> {
    let outer = rounded_rect([10.0, 10.0, 230.0, 190.0], 16.0)?;
    let inner = rounded_rect([40.0, 40.0, 200.0, 160.0], 12.0)?;
    let first = rounded_rect([40.0, 40.0, 100.0, 90.0], 4.0)?;
    let second = rounded_rect([130.0, 40.0, 200.0, 90.0], 4.0)?;
    let packed = pack_scene(|leaf| {
        leaf.clipped(outer, |outer_inside| {
            outer_inside.clipped(inner, |inner_inside| {
                inner_inside.fill_rounded_rect(first, solid());
                inner_inside.fill_rounded_rect(second, solid());
            });
        });
        Ok(())
    })?;
    assert_eq!(packed.groups, [MenuGroup::Clipped.group()]);
    assert_eq!(packed.clips.len(), 2);
    assert_eq!(packed.clips[0][1], 1);
    assert_eq!(packed.clips[1][1], 1);
    assert_eq!(packed.clips[0][0], packed.clips[1][0]);
    let kept_outline_at = packed.word_at(packed.clips[0][0]).map(|word| word[0]);
    let kept_bounds = kept_outline_at
        .and_then(|at| packed.word_at(at))
        .map(bytemuck::cast::<Words, [f32; 4]>);
    assert_eq!(kept_bounds, Some([40.0, 40.0, 200.0, 160.0]));
    Ok(())
}

#[test]
fn a_primitive_flush_with_a_fractional_rounded_clip_keeps_clip_bounds_without_clip_features()
-> Result<(), GpuDrawError> {
    let card = rounded_rect([10.5, 10.0, 209.5, 150.0], 16.0)?;
    let divider = RoundedRect::sharp(PixelRect::from_edges(10.5, 50.0, 209.5, 52.0)?);
    let packed = pack_scene(|leaf| {
        leaf.clipped(card, |inside| {
            inside.fill_rounded_rect(divider, solid());
        });
        Ok(())
    })?;
    assert_eq!(packed.groups, [MenuGroup::Rects.group()]);
    assert_eq!(packed.clips.len(), 1);
    assert_eq!(packed.clips[0][1], 0);
    assert_eq!(packed.clips[0][2], 1);
    assert_eq!(packed.bounds, [[10.5, 10.0, 209.5, 150.0]]);
    Ok(())
}

#[test]
fn a_retained_leaf_placed_inside_a_rounded_clip_keeps_its_placement_clip()
-> Result<(), GpuDrawError> {
    let card = rounded_rect([10.0, 10.0, 210.0, 150.0], 16.0)?;
    let rect = RoundedRect::sharp(PixelRect::from_edges(40.0, 40.0, 120.0, 90.0)?);
    let leaf = RetainedLeaf::record(|recorded| {
        recorded.fill_rounded_rect(rect, solid());
    })?;
    let packed = pack_scene(|draft| {
        draft.clipped(card, |inside| {
            inside.place_retained(&leaf);
        });
        Ok(())
    })?;
    assert_eq!(packed.groups, [MenuGroup::Clipped.group()]);
    Ok(())
}

#[test]
fn backdrop_blur_and_composite_strictly_inside_a_rounded_clips_inscribed_band_drop_the_clip()
-> Result<(), GpuDrawError> {
    let card = rounded_rect([10.0, 10.0, 240.0, 240.0], 16.0)?;
    let inside_blur = BackdropBlur {
        region: rounded_rect([40.0, 40.0, 120.0, 120.0], 8.0)?,
        sigma: PositiveScalar::new(2.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    let corner_blur = BackdropBlur {
        region: rounded_rect([10.0, 10.0, 60.0, 60.0], 8.0)?,
        sigma: PositiveScalar::new(2.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    let inside_group_rect = RoundedRect::sharp(PixelRect::from_edges(130.0, 130.0, 200.0, 200.0)?);
    let corner_group_rect = RoundedRect::sharp(PixelRect::from_edges(190.0, 10.0, 240.0, 60.0)?);
    let faded = Group::with_opacity(UnitInterval::new(0.5)?);
    let packed = pack_scene(|leaf| {
        leaf.clipped(card, |inside| {
            inside.backdrop_blur(inside_blur);
            inside.backdrop_blur(corner_blur);
            inside.grouped(faded.clone(), |group| {
                group.fill_rounded_rect(inside_group_rect, solid());
            });
            inside.grouped(faded, |group| {
                group.fill_rounded_rect(corner_group_rect, solid());
            });
        });
        Ok(())
    })?;
    assert_eq!(
        packed.backdrop_groups,
        [MenuGroup::Curves.group(), MenuGroup::Clipped.group()]
    );
    assert_eq!(
        packed.composite_groups,
        [MenuGroup::Rects.group(), MenuGroup::Clipped.group()]
    );
    Ok(())
}

#[test]
fn stripping_an_enclosing_inside_clip_preserves_a_nested_outside_clip_and_its_cutout_hole()
-> Result<(), GpuDrawError> {
    let outer_card = rounded_rect([10.0, 10.0, 250.0, 250.0], 16.0)?;
    let inner_cutout = Clip {
        shape: ClipShape::RoundedRect(rounded_rect([80.0, 80.0, 180.0, 180.0], 8.0)?),
        side: ClipSide::Outside,
    };
    let rect_inside_outer = RoundedRect::sharp(PixelRect::from_edges(40.0, 40.0, 220.0, 220.0)?);
    let packed = pack_scene(|leaf| {
        leaf.clipped(outer_card, |outer_inside| {
            outer_inside.clipped(inner_cutout, |around_hole| {
                around_hole.fill_rounded_rect(rect_inside_outer, solid());
            });
        });
        Ok(())
    })?;
    assert_eq!(packed.groups, [MenuGroup::Clipped.group()]);
    assert_eq!(packed.instance_order_len, 4);
    assert_eq!(packed.clips.len(), 4);
    for words in &packed.clips {
        assert_eq!(words[1], 0);
        assert_eq!(words[2], 1);
        assert_eq!(packed.word_at(words[3]).map(|header| header[0]), Some(1));
    }
    Ok(())
}
