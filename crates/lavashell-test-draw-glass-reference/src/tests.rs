// SPDX-License-Identifier: GPL-3.0-only
use crate::register::register;
use lavashell_draw::{
    AffineTransform, CornerRadii, DrawError, NonNegativeScalar, PixelExtent, PixelRect,
    ProgramRead, ProgramRegisteredTwice, ReadsDestination, RegionProgramCall, RoundedBox,
    RoundedRect, WorkingImage, WorkingPixel,
};
use lavashell_draw_glass::{BoxUnion, Optics, RoundedLens, UnionLens};
use lavashell_store::Store;
use lavashell_test_draw_reference_programs::{
    BoundProgram, ProgramPlacement, ReferenceBindingFailure, ReferencePrograms,
};

#[derive(Debug, thiserror::Error)]
enum GlassTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Programs(#[from] ProgramRegisteredTwice),
    #[error(transparent)]
    Binding(#[from] ReferenceBindingFailure),
}

const SIDE: u32 = 64;

fn glass_box_at(x: f64) -> Result<RoundedBox, DrawError> {
    RoundedBox::of(&RoundedRect::new(
        PixelRect::from_origin_size(x, 8.0, 48.0, 48.0)?,
        CornerRadii::uniform(12.0)?,
    ))
}

fn glass_box() -> Result<RoundedBox, DrawError> {
    glass_box_at(8.0)
}

fn optics(refraction: f64, dispersion: f64, rim: f64) -> Result<Optics, DrawError> {
    Ok(Optics {
        refraction: NonNegativeScalar::new(refraction)?,
        dispersion: NonNegativeScalar::new(dispersion)?,
        rim: NonNegativeScalar::new(rim)?,
    })
}

fn backdrop(
    width: u32,
    channels: impl Fn(u32, u32) -> [f64; 4],
) -> Result<WorkingImage, DrawError> {
    let mut image = WorkingImage::transparent(PixelExtent::new(width, SIDE)?);
    for y in 0..SIDE {
        for x in 0..width {
            *image.pixel_mut(x, y) = WorkingPixel::new(channels(x, y))?;
        }
    }
    Ok(image)
}

fn horizontal_ramp(width: u32) -> Result<WorkingImage, DrawError> {
    backdrop(width, |x, _| {
        let level = (f64::from(x) + 0.5) / f64::from(width);
        [level, level, level, 1.0]
    })
}

fn through_glass(
    call: impl Into<RegionProgramCall>,
    image: &WorkingImage,
    (x, y): (u32, u32),
) -> Result<[f64; 4], GlassTestFailure> {
    let mut registered = Store::default();
    register(&mut registered);
    let programs = ReferencePrograms::registered_in(&registered)?;
    let call = call.into();
    let placement = ProgramPlacement::new(AffineTransform::IDENTITY)?;
    let seen = match programs.bind(call.call(), placement)? {
        BoundProgram::Coverage(glass) => glass((x, y))?,
        BoundProgram::ReadingInput(glass) => glass((x, y), image)?,
    };
    Ok(seen.channels())
}

fn rounded_glass(optics: Optics) -> Result<RegionProgramCall, DrawError> {
    Ok(RoundedLens::call(optics, glass_box()?, None)?.into())
}

#[test]
fn glass_without_a_rim_leaves_a_uniform_backdrop_as_it_is() -> Result<(), GlassTestFailure> {
    let colour = [0.1, 0.2, 0.3, 0.5];
    let image = backdrop(SIDE, |_, _| colour)?;
    let optics = optics(6.0, 2.0, 0.0)?;
    for site in [(32, 32), (9, 32), (32, 54), (10, 10)] {
        let seen = through_glass(rounded_glass(optics)?, &image, site)?;
        for (seen, given) in seen.into_iter().zip(colour) {
            assert!(
                (seen - given).abs() < 1e-12,
                "{site:?}: {seen} instead of {given}, beyond the rounding of carrying a channel by its alpha"
            );
        }
    }
    Ok(())
}

#[test]
fn glass_at_an_edge_shows_the_backdrop_from_further_inside() -> Result<(), GlassTestFailure> {
    let image = horizontal_ramp(SIDE)?;
    let optics = optics(6.0, 0.0, 0.0)?;
    let green = |site: (u32, u32)| -> Result<f64, GlassTestFailure> {
        Ok(through_glass(rounded_glass(optics)?, &image, site)?[1])
    };
    let below = |(x, y): (u32, u32)| image.pixel(x, y).channels()[1];
    assert!(green((54, 32))? < below((54, 32)));
    assert!(green((9, 32))? > below((9, 32)));
    Ok(())
}

#[test]
fn dispersion_takes_red_from_nearer_the_edge_and_blue_from_further_inside()
-> Result<(), GlassTestFailure> {
    let image = horizontal_ramp(SIDE)?;
    let optics = optics(6.0, 2.0, 0.0)?;
    let [red, green, blue, _alpha_is_not_dispersed] =
        through_glass(rounded_glass(optics)?, &image, (54, 32))?;
    assert!(red > green, "{red} {green}");
    assert!(green > blue, "{green} {blue}");
    Ok(())
}

#[test]
fn a_lens_samples_its_backdrop_no_further_than_the_reach_it_declares()
-> Result<(), GlassTestFailure> {
    let lens = rounded_glass(optics(6.0, 2.0, 0.0)?)?;
    let declared = ReadsDestination {
        reach: NonNegativeScalar::new(8.0)?,
        blur: None,
    };
    assert_eq!(lens.read(), ProgramRead::Destination(declared));
    let site = (55, 32);
    let grey = [0.5, 0.5, 0.5, 1.0];
    let within_reach = |x: u32, y: u32| {
        let window = declared.reach.get() + 1.0;
        (f64::from(x) - f64::from(site.0)).abs() <= window
            && (f64::from(y) - f64::from(site.1)).abs() <= window
    };
    let image = backdrop(SIDE, |x, y| {
        if within_reach(x, y) {
            grey
        } else {
            [1.0, 0.0, 0.0, 1.0]
        }
    })?;
    assert_eq!(through_glass(lens, &image, site)?, grey);
    Ok(())
}

#[test]
fn the_rim_lights_only_edges_that_face_the_light_from_the_upper_left()
-> Result<(), GlassTestFailure> {
    let grey = [0.5, 0.5, 0.5, 1.0];
    let image = backdrop(SIDE, |_, _| grey)?;
    let optics = optics(0.0, 0.0, 1.0)?;
    let lit = through_glass(rounded_glass(optics)?, &image, (32, 8))?;
    let unlit = through_glass(rounded_glass(optics)?, &image, (32, 55))?;
    assert!(lit[1] > grey[1], "{lit:?}");
    assert_eq!(unlit, grey);
    Ok(())
}

#[test]
fn the_rim_adds_the_same_light_to_colour_and_coverage_over_any_backdrop_alpha()
-> Result<(), GlassTestFailure> {
    let optics = optics(0.0, 0.0, 1.0)?;
    let lit_over = |alpha: f64| -> Result<([f64; 3], [f64; 4]), GlassTestFailure> {
        let given = [0.3, 0.4, 0.5].map(|level| level * alpha);
        let image = backdrop(SIDE, |_, _| [given[0], given[1], given[2], alpha])?;
        let seen = through_glass(rounded_glass(optics)?, &image, (32, 8))?;
        Ok((given, seen))
    };
    let shine = lit_over(0.0)?.1[1];
    assert!(shine > 0.0, "{shine}");
    for alpha in [0.0, 0.25, 0.5, 1.0] {
        let (given, seen) = lit_over(alpha)?;
        for (seen, given) in seen.into_iter().zip(given) {
            assert!(
                (seen - given - shine).abs() < 1e-12,
                "{alpha}: {seen} is not {given} lit by {shine}, beyond the rounding of carrying a channel by its alpha"
            );
        }
        assert!(
            (seen[3] - (alpha + shine).min(1.0)).abs() < 1e-12,
            "{alpha}: coverage {} is not {alpha} lit by {shine}, beyond the rounding of adding them",
            seen[3]
        );
        assert!(
            seen[..3].iter().all(|&channel| channel <= seen[3]),
            "{alpha}: {seen:?}"
        );
    }
    Ok(())
}

#[test]
fn glass_over_a_transparent_backdrop_stays_transparent_where_it_faces_away_from_the_light()
-> Result<(), GlassTestFailure> {
    let image = backdrop(SIDE, |_, _| [0.0; 4])?;
    let optics = optics(6.0, 2.0, 1.0)?;
    for site in [(32, 32), (32, 55), (55, 32)] {
        assert_eq!(
            through_glass(rounded_glass(optics)?, &image, site)?,
            [0.0; 4],
            "{site:?}"
        );
    }
    Ok(())
}

#[test]
fn a_union_far_from_its_other_members_refracts_as_its_nearest_member_alone()
-> Result<(), GlassTestFailure> {
    let width = 256;
    let image = horizontal_ramp(width)?;
    let optics = optics(6.0, 2.0, 1.0)?;
    let rest = [glass_box_at(200.0)?];
    let union = BoxUnion {
        first: glass_box()?,
        rest: &rest,
        spacing: NonNegativeScalar::new(4.0)?,
        extent: PixelRect::from_edges(8.0, 8.0, 248.0, 56.0)?,
    };
    for site in [(54, 32), (50, 30), (52, 20)] {
        assert_eq!(
            through_glass(UnionLens::call(optics, union, None)?, &image, site)?,
            through_glass(rounded_glass(optics)?, &image, site)?,
            "{site:?}"
        );
    }
    Ok(())
}
