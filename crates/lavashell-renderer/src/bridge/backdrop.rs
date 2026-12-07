// SPDX-License-Identifier: GPL-3.0-only
use super::geometry::field_box;
use super::shape_area::ShapeArea;
use super::silhouette::Silhouette;
use super::{BridgeError, Recording, pixel_rect, rounded_rect};
use crate::RecordedProgram;
use lavashell_core::prelude::Glass;
use lavashell_core::shape::{self, Shape, Union, UnionMember};
use lavashell_draw::{
    BackdropBlur, BlurEdgeMode, ClipSide, DestinationBlur, LeafDraft, NonNegativeScalar,
    PositiveScalar, Program, ProgramCall, ProgramLayer, ReadsRegion, RoundedRect,
};
use lavashell_draw_glass::{BoxUnion, Optics, OutlineLens, RoundedLens, UnionLens};

pub(crate) fn record_blurred(
    recording: &Recording<'_>,
    shape: &Shape,
    sigma: f64,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    if sigma == 0.0 {
        return Ok(());
    }
    let sigma = PositiveScalar::new(recording.device_pixels(sigma))?;
    let blurred = |region: RoundedRect| BackdropBlur {
        region,
        sigma,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    if let Shape::Rounded(region) = shape {
        leaf.backdrop_blur(blurred(rounded_rect(*region)?));
    } else if let Some(area) = ShapeArea::of(shape, recording)? {
        let region = RoundedRect::sharp(area.bounds()?);
        leaf.clipped(area.clip(ClipSide::Inside), |inside| {
            inside.backdrop_blur(blurred(region));
        });
    }
    Ok(())
}

enum LensShape<'s> {
    Rounded(shape::RoundedRect),
    Union {
        union: &'s Union,
        first: shape::RoundedRect,
        rest: Vec<shape::RoundedRect>,
    },
    Outline,
}

impl LensShape<'_> {
    const fn program(&self) -> RecordedProgram {
        match self {
            Self::Rounded(_) => RecordedProgram::RoundedLens,
            Self::Union { .. } => RecordedProgram::UnionLens,
            Self::Outline => RecordedProgram::OutlineLens,
        }
    }
}

fn rounded_members(union: &Union) -> Option<Vec<shape::RoundedRect>> {
    (union.members().iter())
        .map(|member| match member {
            UnionMember::Rounded(shape) => Some(*shape),
            UnionMember::Contour(_) | UnionMember::Hollow(_) => None,
        })
        .collect()
}

fn lens_of(shape: &Shape) -> LensShape<'_> {
    match shape {
        Shape::Rounded(region) => LensShape::Rounded(*region),
        Shape::Union(union) => match rounded_members(union).as_deref() {
            Some([first, rest @ ..]) => LensShape::Union {
                union,
                first: *first,
                rest: rest.to_vec(),
            },
            Some([]) | None => LensShape::Outline,
        },
        Shape::Contour(_) | Shape::Hollow(_) => LensShape::Outline,
    }
}

pub(crate) fn lens_is_registered(shape: &Shape, programs: &ProgramLayer) -> bool {
    lens_of(shape).program().is_registered_in(programs)
}

pub(crate) fn record_glass(
    recording: &Recording<'_>,
    shape: &Shape,
    glass: Glass,
    sigma: f64,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    let optics = Optics {
        refraction: NonNegativeScalar::new(glass.refraction.get().get())?,
        dispersion: NonNegativeScalar::new(glass.dispersion.get().get())?,
        rim: NonNegativeScalar::new(glass.rim.get())?,
    };
    let blur = (sigma > 0.0)
        .then(|| PositiveScalar::new(recording.device_pixels(sigma)))
        .transpose()?
        .map(|sigma| DestinationBlur {
            sigma,
            edge: BlurEdgeMode::Clamp,
        });
    match lens_of(shape) {
        LensShape::Rounded(region) => {
            let call = RoundedLens::call(optics, field_box(region)?, blur)?;
            leaf.run_program(rounded_rect(region)?, call);
        }
        LensShape::Union { union, first, rest } => {
            let rest = (rest.into_iter())
                .map(field_box)
                .collect::<Result<Vec<_>, _>>()?;
            let lens = BoxUnion {
                first: field_box(first)?,
                rest: &rest,
                spacing: NonNegativeScalar::new(union.spacing().get())?,
                extent: pixel_rect(union.bounds())?,
            };
            let call = UnionLens::call(optics, lens, blur)?;
            if let Some(area) = ShapeArea::of(shape, recording)? {
                run_inside(&area, call, leaf)?;
            }
        }
        LensShape::Outline => {
            let silhouette = Silhouette::of(shape, recording)?;
            let bounds = shape.bounds();
            let lens_radius = NonNegativeScalar::new(bounds.width.min(bounds.height).get() / 2.0)?;
            let call = OutlineLens::call(optics, &silhouette.contour_field()?, lens_radius, blur)?;
            run_inside(&ShapeArea::Outline(silhouette), call, leaf)?;
        }
    }
    Ok(())
}

fn run_inside<P: Program<Reads: ReadsRegion>>(
    area: &ShapeArea,
    call: ProgramCall<P>,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    let region = RoundedRect::sharp(area.bounds()?);
    leaf.clipped(area.clip(ClipSide::Inside), |inside| {
        inside.run_program(region, call);
    });
    Ok(())
}
