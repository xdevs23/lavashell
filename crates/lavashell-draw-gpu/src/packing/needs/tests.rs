// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use ShaderFeature::{
    AxisRounded, Clips, Crossings, Edges, Gradient, PartialCoverage, Paths, Shadow,
};
use lavashell_enum_values::FlagSet;

#[test]
fn a_shape_with_one_region_needs_its_feature_and_what_it_implies_but_no_crossings() {
    let curve = PieceNeeds::regions(Edges, 1);
    assert_eq!(
        curve.shader_features(),
        ShaderFeatures::new([PartialCoverage, AxisRounded, Edges])
    );
    let path = PieceNeeds::regions(Paths, 1);
    assert_eq!(
        path.shader_features(),
        ShaderFeatures::new([PartialCoverage, AxisRounded, Edges, Crossings, Paths])
    );
}

#[test]
fn two_regions_of_a_piece_need_crossings() {
    let band = PieceNeeds::regions(Edges, 2);
    assert_eq!(
        band.shader_features(),
        ShaderFeatures::new([PartialCoverage, AxisRounded, Edges, Crossings])
    );
    let curve_under_a_clip =
        PieceNeeds::regions(Edges, 1).and(PieceNeeds::regions(Edges, 1).clipped());
    assert_eq!(
        curve_under_a_clip.shader_features(),
        ShaderFeatures::new([PartialCoverage, AxisRounded, Edges, Crossings, Clips])
    );
}

#[test]
fn a_clip_list_without_regions_needs_nothing_and_with_one_needs_the_clip_feature() {
    assert_eq!(
        PieceNeeds::default().clipped().shader_features(),
        ShaderFeatures::default()
    );
    let sharp_rect_under_a_clip = PieceNeeds::regions(Edges, 1).clipped();
    assert_eq!(
        sharp_rect_under_a_clip.shader_features(),
        ShaderFeatures::new([PartialCoverage, AxisRounded, Edges, Clips])
    );
}

#[test]
fn paint_and_shadow_features_join_the_shape_needs_without_regions() {
    let shaded = PieceNeeds::feature(Shadow).and(PieceNeeds::feature(Gradient));
    assert_eq!(
        shaded.shader_features(),
        ShaderFeatures::new([PartialCoverage, Shadow, Gradient])
    );
    let axis = PieceNeeds::feature(AxisRounded);
    assert_eq!(
        axis.shader_features(),
        ShaderFeatures::new([PartialCoverage, AxisRounded])
    );
    let partial = PieceNeeds::partial_coverage();
    assert_eq!(
        partial.shader_features(),
        ShaderFeatures::new([PartialCoverage])
    );
    assert!(partial.is_only_box_coverage());
    assert!(PieceNeeds::default().is_only_box_coverage());
    assert!(!PieceNeeds::feature(AxisRounded).is_only_box_coverage());
    assert!(!PieceNeeds::regions(Edges, 1).is_only_box_coverage());

    assert_eq!(
        PieceNeeds::for_instance([ShapeKind::Rect.code(), 0, 1, 0], [0; 4]),
        PieceNeeds::default()
    );
    assert_eq!(
        PieceNeeds::for_instance([ShapeKind::Rect.code(), 0, 0, 0], [0; 4]),
        partial
    );
    assert_eq!(
        PieceNeeds::for_instance([ShapeKind::Rect.code(), 0, 1, 0], [0, 0, 1, 0]),
        partial
    );
}
