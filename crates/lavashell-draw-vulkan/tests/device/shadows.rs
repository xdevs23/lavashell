// SPDX-License-Identifier: GPL-3.0-only
use super::{VulkanTestFailure, parity_with_reference, rect, rounded};
use lavashell_draw::{
    AffineTransform, CornerRadii, CornerRadius, DrawError, FrameSceneRef, FrameSession, LeafDraft,
    PixelExtent, PositiveScalar, RoundedRect, RoundedShadow, ShadowInterior, WorkingColor,
};

const SIGMAS: [f64; 10] = [0.2, 0.5, 1.0, 1.09, 1.1, 2.0, 4.0, 8.0, 24.0, 48.0];
const SIGMAS_FINER_THAN_F32_RESOLVES: [f64; 2] = [1e-40, 1e-20];

#[derive(Clone, Copy)]
struct Backdrop {
    name: &'static str,
    clear: [u8; 3],
    shadow: [u8; 3],
}

const BACKDROPS: [Backdrop; 2] = [
    Backdrop {
        name: "bright shadow over a dark background",
        clear: [6, 7, 9],
        shadow: [255, 250, 240],
    },
    Backdrop {
        name: "black shadow over a bright background",
        clear: [250, 251, 253],
        shadow: [0, 0, 0],
    },
];

fn elliptical_corners(
    [top_left, top_right, bottom_right, bottom_left]: [(f64, f64); 4],
) -> Result<CornerRadii, DrawError> {
    let corner = |(x, y): (f64, f64)| CornerRadius::elliptical(x, y);
    Ok(CornerRadii::new(
        corner(top_left)?,
        corner(top_right)?,
        corner(bottom_right)?,
        corner(bottom_left)?,
    ))
}

fn casters() -> Result<[RoundedRect; 6], DrawError> {
    let sharp = rounded([10.3, 9.6, 50.0, 40.2], 0.0)?;
    let rounded_card = rounded([62.0, 8.5, 110.4, 44.0], 9.0)?;
    let pill = rounded([122.0, 14.0, 168.0, 34.0], 10.0)?;
    let circle = rounded([14.0, 64.0, 50.0, 100.0], 18.0)?;
    let overlapping_corner_bands = RoundedRect::new(
        rect(66.25, 58.5, 160.0, 118.0)?,
        elliptical_corners([(12.0, 40.0), (6.0, 10.0), (14.0, 42.0), (9.0, 15.0)])?,
    );
    let radii_beyond_its_sides = RoundedRect::new(
        rect(20.0, 106.0, 58.0, 124.0)?,
        elliptical_corners([(30.0, 12.0), (10.0, 20.0), (26.0, 8.0), (14.0, 16.0)])?,
    );
    Ok([
        sharp,
        rounded_card,
        pill,
        circle,
        overlapping_corner_bands,
        radii_beyond_its_sides,
    ])
}

fn draw_shadows(
    leaf: &mut LeafDraft,
    casters: &[RoundedRect],
    sigma: PositiveScalar,
    color: WorkingColor,
) {
    let interiors = ShadowInterior::ALL.into_iter().cycle();
    for (caster, interior) in casters.iter().zip(interiors) {
        leaf.rounded_shadow(RoundedShadow {
            caster: *caster,
            sigma,
            color,
            interior,
        });
    }
}

fn shadow_scene(
    session: &mut FrameSession,
    backdrop: Backdrop,
    build: impl FnOnce(&mut LeafDraft, WorkingColor),
) -> Result<FrameSceneRef<'_>, DrawError> {
    let [r, g, b] = backdrop.clear;
    let [shadow_r, shadow_g, shadow_b] = backdrop.shadow;
    let mut draft = session.begin(PixelExtent::new(176, 128)?);
    draft.clear(WorkingColor::from_srgb_u8(r, g, b, 255));
    draft.draw(|leaf| {
        build(
            leaf,
            WorkingColor::from_srgb_u8(shadow_r, shadow_g, shadow_b, 255),
        );
    });
    Ok(draft.finish_borrowed())
}

fn assert_shadows_match_reference(
    casters: &[RoundedRect],
    sigma: f64,
    scene_name: &str,
) -> Result<(), VulkanTestFailure> {
    let sigma_value = PositiveScalar::new(sigma)?;
    for backdrop in BACKDROPS {
        let mut session = FrameSession::default();
        let scene = shadow_scene(&mut session, backdrop, |leaf, color| {
            draw_shadows(leaf, casters, sigma_value, color);
        })?;
        parity_with_reference(scene)?
            .assert_within_bounds(&format!("{scene_name}, sigma {sigma}, {}", backdrop.name));
    }
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_shadows_of_every_corner_shape_at_every_sigma()
-> Result<(), VulkanTestFailure> {
    let casters = casters()?;
    for sigma in SIGMAS {
        assert_shadows_match_reference(&casters, sigma, "untransformed")?;
    }
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_shadows_whose_sigma_is_finer_than_f32_resolves()
-> Result<(), VulkanTestFailure> {
    let casters = casters()?;
    for sigma in SIGMAS_FINER_THAN_F32_RESOLVES {
        assert_shadows_match_reference(&casters, sigma, "sharp caster")?;
    }
    Ok(())
}

#[test]
fn vulkan_matches_reference_on_shadows_under_scale_rotation_and_skew()
-> Result<(), VulkanTestFailure> {
    let casters = casters()?;
    let transforms = [
        ("shrunk", AffineTransform::scale(0.45, 0.45)?),
        (
            "magnified",
            AffineTransform::translation(-40.0, -10.0)?
                .concat(AffineTransform::scale(2.5, 2.5)?)?,
        ),
        (
            "rotated",
            AffineTransform::translation(70.0, -30.0)?.concat(AffineTransform::rotation(0.6)?)?,
        ),
        (
            "skewed",
            AffineTransform::new([0.8, 0.15, -0.3, 0.8, 30.0, 4.0])?,
        ),
    ];
    for sigma in [SIGMAS_FINER_THAN_F32_RESOLVES[0], 1.0, 6.0] {
        let sigma_value = PositiveScalar::new(sigma)?;
        for (transform_name, transform) in transforms {
            for backdrop in BACKDROPS {
                let mut session = FrameSession::default();
                let scene = shadow_scene(&mut session, backdrop, |leaf, color| {
                    leaf.transformed(transform, |transformed| {
                        draw_shadows(transformed, &casters, sigma_value, color);
                    });
                })?;
                parity_with_reference(scene)?.assert_within_bounds(&format!(
                    "{transform_name}, sigma {sigma}, {}",
                    backdrop.name
                ));
            }
        }
    }
    Ok(())
}
