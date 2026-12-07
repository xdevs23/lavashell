// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{CountedValue, VulkanDrawError};
use crate::packing::{
    BLENDED_MEMBER_COUNT, FIELD_TILE_LEVELS, FIELD_TILE_PIXELS, PATH_TILE_PIXELS,
};
use crate::records::{
    FieldHeaderRecord, FieldMemberRecord, GradientStopRecord, InstanceRecord, Words, word_index,
    words_of,
};
use crate::shader_codes::{
    BrushKind, ClipOutlineKind, ExternalFiltering, FieldAreaKind, FieldMemberKind, FieldNodeKind,
    GradientGeometry, LayerTint, MemberAreaKind, OutputChannels, ShaderCode, ShapeKind,
    SpaceCoordinates,
};
use lavashell_draw::{
    ACHROMATIC_CHROMA, AtlasFormat, BlendMode, BlurEdgeMode, BlurPyramidPlan, ClipSide,
    ColorPrimaries, ExternalAlpha, FillRule, GradientExtend, GroupLayer, HLG_A, HLG_B, HLG_C,
    HLG_PEAK_IN_WORKING_UNITS, HLG_SYSTEM_GAMMA, HuePath, ImageSampling,
    LINEAR_SRGB_FROM_OKLAB_LMS, OKLAB_LMS_ROOTS_FROM_OKLAB, PQ_C1, PQ_C2, PQ_C3, PQ_M1, PQ_M2,
    PQ_PEAK_IN_WORKING_UNITS, REC2020_LUMA, SCRGB_WORKING_SCALE, SMOOTH_MIN_QUADRATIC_FACTOR,
    SampledTransfer, ShadowInterior, SweepDirection, TransferFunction, UNPREMULTIPLIED_ALPHA_FLOOR,
    narrow_f64_to_f32, ordered_dither_offsets,
};
use std::fmt;
use std::mem::offset_of;

enum ConstantValue {
    Code(u32),
    Float(f32),
    Vector(Vec<f32>),
    Rows(Vec<Vec<f32>>),
}

struct WgslConstant {
    name: String,
    value: ConstantValue,
}

struct Floats<'values>(&'values [f32]);

impl fmt::Display for Floats<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "vec{}<f32>(", self.0.len())?;
        for (at, value) in self.0.iter().enumerate() {
            let separator = if at == 0 { "" } else { ", " };
            write!(formatter, "{separator}{value:?}f")?;
        }
        write!(formatter, ")")
    }
}

impl fmt::Display for WgslConstant {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = &self.name;
        match &self.value {
            ConstantValue::Code(code) => writeln!(formatter, "const {name}: u32 = {code}u;"),
            ConstantValue::Float(value) => writeln!(formatter, "const {name}: f32 = {value:?}f;"),
            ConstantValue::Vector(values) => {
                let length = values.len();
                writeln!(
                    formatter,
                    "const {name}: vec{length}<f32> = {};",
                    Floats(values)
                )
            }
            ConstantValue::Rows(rows) => {
                let columns = rows.first().map_or(0, Vec::len);
                let kind = format!("array<vec{columns}<f32>, {}>", rows.len());
                write!(formatter, "const {name}: {kind} = {kind}(")?;
                for (at, row) in rows.iter().enumerate() {
                    let separator = if at == 0 { "" } else { ", " };
                    write!(formatter, "{separator}{}", Floats(row))?;
                }
                writeln!(formatter, ");")
            }
        }
    }
}

fn screaming_snake(name: &str) -> String {
    let mut screaming = String::new();
    for (at, character) in name.chars().enumerate() {
        if at > 0 && character.is_uppercase() {
            screaming.push('_');
        }
        screaming.push(character.to_ascii_uppercase());
    }
    screaming
}

fn codes<Code: ShaderCode>() -> impl Iterator<Item = WgslConstant> {
    Code::VALUES.iter().map(|value| WgslConstant {
        name: format!(
            "{}_{}",
            Code::PREFIX,
            screaming_snake(&format!("{value:?}"))
        ),
        value: ConstantValue::Code(value.code()),
    })
}

fn narrowed_one(name: &'static str, value: f64) -> Result<f32, VulkanDrawError> {
    narrow_f64_to_f32(value).map_err(|source| VulkanDrawError::ShaderConstant {
        name,
        source: source.into(),
    })
}

fn narrowed(name: &'static str, values: &[f64]) -> Result<Vec<f32>, VulkanDrawError> {
    (values.iter())
        .map(|value| narrowed_one(name, *value))
        .collect()
}

fn float(name: &'static str, value: f64) -> Result<WgslConstant, VulkanDrawError> {
    Ok(WgslConstant {
        name: name.to_owned(),
        value: ConstantValue::Float(narrowed_one(name, value)?),
    })
}

fn rows<const COLUMNS: usize>(
    name: &'static str,
    rows: &[[f64; COLUMNS]],
) -> Result<WgslConstant, VulkanDrawError> {
    let rows = (rows.iter())
        .map(|row| narrowed(name, row))
        .collect::<Result<_, _>>()?;
    Ok(WgslConstant {
        name: name.to_owned(),
        value: ConstantValue::Rows(rows),
    })
}

fn code(name: &'static str, value: u32) -> WgslConstant {
    WgslConstant {
        name: name.to_owned(),
        value: ConstantValue::Code(value),
    }
}

fn word_count(name: &'static str, count: usize) -> Result<WgslConstant, VulkanDrawError> {
    Ok(code(
        name,
        u32::try_from(count).map_err(VulkanDrawError::range(CountedValue::FrameDataWords))?,
    ))
}

fn instance_field(name: &'static str, offset: usize) -> Result<WgslConstant, VulkanDrawError> {
    Ok(WgslConstant {
        name: name.to_owned(),
        value: ConstantValue::Code(word_index(offset / size_of::<Words>())?),
    })
}

fn field_constants() -> Result<[WgslConstant; 5], VulkanDrawError> {
    Ok([
        word_count("FIELD_HEADER_WORDS", words_of::<FieldHeaderRecord>())?,
        word_count("FIELD_MEMBER_WORDS", words_of::<FieldMemberRecord>())?,
        code("FIELD_TILE_LEVELS", FIELD_TILE_LEVELS),
        float("FIELD_TILE_PIXELS", f64::from(FIELD_TILE_PIXELS))?,
        word_count("FIELD_BLENDED_MEMBER_COUNT", BLENDED_MEMBER_COUNT)?,
    ])
}

fn transfer_constants() -> Result<[WgslConstant; 12], VulkanDrawError> {
    Ok([
        float("PQ_PEAK_IN_WORKING_UNITS", PQ_PEAK_IN_WORKING_UNITS)?,
        float("PQ_M1", PQ_M1)?,
        float("PQ_M2", PQ_M2)?,
        float("PQ_C1", PQ_C1)?,
        float("PQ_C2", PQ_C2)?,
        float("PQ_C3", PQ_C3)?,
        float("SCRGB_WORKING_SCALE", SCRGB_WORKING_SCALE)?,
        float("HLG_PEAK_IN_WORKING_UNITS", HLG_PEAK_IN_WORKING_UNITS)?,
        float("HLG_SYSTEM_GAMMA", HLG_SYSTEM_GAMMA)?,
        float("HLG_A", HLG_A)?,
        float("HLG_B", HLG_B)?,
        float("HLG_C", HLG_C)?,
    ])
}

pub(crate) fn wgsl_prelude() -> Result<String, VulkanDrawError> {
    let instance_words = u32::try_from(words_of::<InstanceRecord>())
        .map_err(VulkanDrawError::range(CountedValue::FrameDataWords))?;
    let stop_size = u32::try_from(words_of::<GradientStopRecord>())
        .map_err(VulkanDrawError::range(CountedValue::FrameDataWords))?;
    let ordered_dither = ordered_dither_offsets();
    let dither_side = u32::try_from(ordered_dither.len())
        .map_err(VulkanDrawError::range(CountedValue::RecordEntries))?;
    let downsample_taps =
        BlurPyramidPlan::downsample_taps().map(|(offset, weight)| [f64::from(offset), weight]);
    let downsample_tap_count = u32::try_from(downsample_taps.len())
        .map_err(VulkanDrawError::range(CountedValue::RecordEntries))?;
    let constants = (codes::<ShapeKind>())
        .chain(codes::<BrushKind>())
        .chain(codes::<GradientGeometry>())
        .chain(codes::<SpaceCoordinates>())
        .chain(codes::<LayerTint>())
        .chain(codes::<HuePath>())
        .chain(codes::<GradientExtend>())
        .chain(codes::<SweepDirection>())
        .chain(codes::<FillRule>())
        .chain(codes::<ClipOutlineKind>())
        .chain(codes::<ClipSide>())
        .chain(codes::<GroupLayer>())
        .chain(codes::<ShadowInterior>())
        .chain(codes::<BlurEdgeMode>())
        .chain(codes::<BlendMode>())
        .chain(codes::<AtlasFormat>())
        .chain(codes::<ImageSampling>())
        .chain(codes::<SampledTransfer>())
        .chain(codes::<ExternalAlpha>())
        .chain(codes::<ExternalFiltering>())
        .chain(codes::<TransferFunction>())
        .chain(codes::<OutputChannels>())
        .chain(codes::<FieldMemberKind>())
        .chain(codes::<FieldAreaKind>())
        .chain(codes::<MemberAreaKind>())
        .chain(codes::<FieldNodeKind>())
        .chain(field_constants()?)
        .chain(transfer_constants()?)
        .chain([
            WgslConstant {
                name: "INSTANCE_WORDS".to_owned(),
                value: ConstantValue::Code(instance_words),
            },
            instance_field("INSTANCE_QUAD", offset_of!(InstanceRecord, quad))?,
            instance_field(
                "INSTANCE_CLIP_BOUNDS",
                offset_of!(InstanceRecord, clip_bounds),
            )?,
            instance_field("INSTANCE_COLOR", offset_of!(InstanceRecord, color))?,
            instance_field("INSTANCE_SHAPE", offset_of!(InstanceRecord, shape))?,
            instance_field("INSTANCE_CLIPS", offset_of!(InstanceRecord, clips))?,
            instance_field("INSTANCE_PAINT", offset_of!(InstanceRecord, paint))?,
            instance_field("INSTANCE_PAINT_X", offset_of!(InstanceRecord, paint_x))?,
            instance_field("INSTANCE_PAINT_Y", offset_of!(InstanceRecord, paint_y))?,
            instance_field("INSTANCE_PLACEMENT", offset_of!(InstanceRecord, placement))?,
            WgslConstant {
                name: "STOP_SIZE".to_owned(),
                value: ConstantValue::Code(stop_size),
            },
            WgslConstant {
                name: "ORDERED_DITHER_SIDE".to_owned(),
                value: ConstantValue::Code(dither_side),
            },
            WgslConstant {
                name: "REC2020_LUMA".to_owned(),
                value: ConstantValue::Vector(narrowed("REC2020_LUMA", &REC2020_LUMA)?),
            },
            float("PATH_TILE_PIXELS", f64::from(PATH_TILE_PIXELS))?,
            float("SMOOTH_MIN_QUADRATIC_FACTOR", SMOOTH_MIN_QUADRATIC_FACTOR)?,
            float("ACHROMATIC_CHROMA", ACHROMATIC_CHROMA)?,
            float("UNPREMULTIPLIED_ALPHA_FLOOR", UNPREMULTIPLIED_ALPHA_FLOOR)?,
            float(
                "UPSAMPLE_NEAR_WEIGHT",
                BlurPyramidPlan::upsample_near_weight(),
            )?,
            WgslConstant {
                name: "DOWNSAMPLE_TAP_COUNT".to_owned(),
                value: ConstantValue::Code(downsample_tap_count),
            },
            rows("DOWNSAMPLE_TAPS", &downsample_taps)?,
            rows(
                "REC2020_FROM_SRGB",
                &ColorPrimaries::Srgb
                    .to_primaries(ColorPrimaries::Rec2020)
                    .rows(),
            )?,
            rows("OKLAB_LMS_ROOTS_FROM_OKLAB", &OKLAB_LMS_ROOTS_FROM_OKLAB)?,
            rows("ORDERED_DITHER", &ordered_dither)?,
            rows("LINEAR_SRGB_FROM_OKLAB_LMS", &LINEAR_SRGB_FROM_OKLAB_LMS)?,
        ]);
    Ok(constants.map(|constant| constant.to_string()).collect())
}
