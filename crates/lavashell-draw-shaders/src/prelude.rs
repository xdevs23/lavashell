// SPDX-License-Identifier: GPL-3.0-only
use crate::error::DrawShaderError;
use crate::frame_tables::TEXEL_TABLE_WORDS_PER_TEXEL;
use crate::records::{
    FieldHeaderRecord, FieldMemberRecord, GradientStopRecord, InstanceRecord, Words, words_of,
};
use crate::shader_codes::{
    BrushKind, ClipOutlineKind, ExternalFiltering, FieldAreaKind, FieldMemberKind, FieldNodeKind,
    GradientGeometry, GradientOutputSpace, LayerTint, LayerUpsample, MaskSampling, MemberAreaKind,
    OutputChannels, ShaderCode, ShapeKind, SpaceCoordinates, ToneMapMode,
};
use crate::target::ShaderTarget;
use crate::tiles::{BLENDED_MEMBER_COUNT, FIELD_TILE_LEVELS, FIELD_TILE_PIXELS};
use lavashell_draw::{
    ACHROMATIC_CHROMA, BlendMode, BlurEdgeMode, BlurPyramidPlan, ClipSide, ColorPrimaries,
    ExternalAlpha, FillRule, GamutMatrix, GradientExtend, GroupLayer, HLG_A, HLG_B, HLG_C,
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

fn narrowed_one(name: &'static str, value: f64) -> Result<f32, DrawShaderError> {
    narrow_f64_to_f32(value).map_err(|source| DrawShaderError::ShaderConstant { name, source })
}

fn narrowed(name: &'static str, values: &[f64]) -> Result<Vec<f32>, DrawShaderError> {
    (values.iter())
        .map(|value| narrowed_one(name, *value))
        .collect()
}

fn float(name: &'static str, value: f64) -> Result<WgslConstant, DrawShaderError> {
    Ok(WgslConstant {
        name: name.to_owned(),
        value: ConstantValue::Float(narrowed_one(name, value)?),
    })
}

fn rows<const COLUMNS: usize>(
    name: &'static str,
    rows: &[[f64; COLUMNS]],
) -> Result<WgslConstant, DrawShaderError> {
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

fn counted(name: &'static str, count: usize) -> Result<WgslConstant, DrawShaderError> {
    let value =
        u32::try_from(count).map_err(|source| DrawShaderError::ShaderCount { name, source })?;
    Ok(code(name, value))
}

fn instance_field(name: &'static str, offset: usize) -> Result<WgslConstant, DrawShaderError> {
    counted(name, offset / size_of::<Words>())
}

fn field_constants() -> Result<[WgslConstant; 5], DrawShaderError> {
    Ok([
        counted("FIELD_HEADER_WORDS", words_of::<FieldHeaderRecord>())?,
        counted("FIELD_MEMBER_WORDS", words_of::<FieldMemberRecord>())?,
        code("FIELD_TILE_LEVELS", FIELD_TILE_LEVELS),
        float("FIELD_TILE_PIXELS", f64::from(FIELD_TILE_PIXELS))?,
        counted("FIELD_BLENDED_MEMBER_COUNT", BLENDED_MEMBER_COUNT)?,
    ])
}

fn transfer_constants() -> Result<[WgslConstant; 12], DrawShaderError> {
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

fn bilinear_quad_constants(
    lo_name: &'static str,
    hi_name: &'static str,
    quad_weight_name: &'static str,
    taps: [(f64, f64); 2],
) -> Result<[WgslConstant; 3], DrawShaderError> {
    let [(lo_offset, lo_weight), (hi_offset, hi_weight)] = taps;
    Ok([
        float(lo_name, lo_offset)?,
        float(hi_name, hi_offset)?,
        float(quad_weight_name, lo_weight * hi_weight)?,
    ])
}

fn blur_constants() -> Result<[WgslConstant; 12], DrawShaderError> {
    let downsample_taps =
        BlurPyramidPlan::downsample_taps().map(|(offset, weight)| [f64::from(offset), weight]);
    let quarter_taps =
        BlurPyramidPlan::downsample4_taps().map(|(offset, weight)| [f64::from(offset), weight]);
    let [half_lo, half_hi, half_quad_weight] = bilinear_quad_constants(
        "DOWNSAMPLE_BILINEAR_LO",
        "DOWNSAMPLE_BILINEAR_HI",
        "DOWNSAMPLE_BILINEAR_QUAD_WEIGHT",
        BlurPyramidPlan::downsample_bilinear_taps(),
    )?;
    let [quarter_lo, quarter_hi, quarter_quad_weight] = bilinear_quad_constants(
        "DOWNSAMPLE4_BILINEAR_LO",
        "DOWNSAMPLE4_BILINEAR_HI",
        "DOWNSAMPLE4_BILINEAR_QUAD_WEIGHT",
        BlurPyramidPlan::downsample4_bilinear_taps(),
    )?;
    Ok([
        float(
            "UPSAMPLE_NEAR_WEIGHT",
            BlurPyramidPlan::upsample_near_weight(),
        )?,
        WgslConstant {
            name: "UPSAMPLE4_WEIGHTS_AFTER".to_owned(),
            value: ConstantValue::Vector(narrowed(
                "UPSAMPLE4_WEIGHTS_AFTER",
                &BlurPyramidPlan::upsample4_weights_after(),
            )?),
        },
        counted("DOWNSAMPLE_TAP_COUNT", downsample_taps.len())?,
        counted("DOWNSAMPLE4_TAP_COUNT", quarter_taps.len())?,
        half_lo,
        half_hi,
        half_quad_weight,
        quarter_lo,
        quarter_hi,
        quarter_quad_weight,
        rows("DOWNSAMPLE_TAPS", &downsample_taps)?,
        rows("DOWNSAMPLE4_TAPS", &quarter_taps)?,
    ])
}

pub(crate) fn wgsl_prelude(target: ShaderTarget) -> Result<String, DrawShaderError> {
    let ordered_dither = ordered_dither_offsets();
    let rec2020_from_srgb = ColorPrimaries::Srgb.to_primaries(ColorPrimaries::Rec2020);
    let srgb_from_rec2020 = ColorPrimaries::Rec2020.to_primaries(ColorPrimaries::Srgb);
    let linear_rec2020_from_oklab_lms = rec2020_from_srgb
        .mul_mat(GamutMatrix::from_rows(LINEAR_SRGB_FROM_OKLAB_LMS))
        .rows();
    let constants = (codes::<ShapeKind>())
        .chain(codes::<BrushKind>())
        .chain(codes::<GradientGeometry>())
        .chain(codes::<GradientOutputSpace>())
        .chain(codes::<SpaceCoordinates>())
        .chain(codes::<LayerTint>())
        .chain(codes::<LayerUpsample>())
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
        .chain(codes::<MaskSampling>())
        .chain(codes::<ImageSampling>())
        .chain(codes::<SampledTransfer>())
        .chain(codes::<ExternalAlpha>())
        .chain(codes::<ExternalFiltering>())
        .chain(codes::<ToneMapMode>())
        .chain(codes::<TransferFunction>())
        .chain(codes::<OutputChannels>())
        .chain(codes::<FieldMemberKind>())
        .chain(codes::<FieldAreaKind>())
        .chain(codes::<MemberAreaKind>())
        .chain(codes::<FieldNodeKind>())
        .chain(field_constants()?)
        .chain(transfer_constants()?)
        .chain(blur_constants()?)
        .chain([
            counted("INSTANCE_WORDS", words_of::<InstanceRecord>())?,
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
            counted("STOP_SIZE", words_of::<GradientStopRecord>())?,
            counted("ORDERED_DITHER_SIDE", ordered_dither.len())?,
            WgslConstant {
                name: "REC2020_LUMA".to_owned(),
                value: ConstantValue::Vector(narrowed("REC2020_LUMA", &REC2020_LUMA)?),
            },
            float("SMOOTH_MIN_QUADRATIC_FACTOR", SMOOTH_MIN_QUADRATIC_FACTOR)?,
            float("ACHROMATIC_CHROMA", ACHROMATIC_CHROMA)?,
            float("UNPREMULTIPLIED_ALPHA_FLOOR", UNPREMULTIPLIED_ALPHA_FLOOR)?,
            counted("TEXEL_TABLE_WORDS_PER_TEXEL", TEXEL_TABLE_WORDS_PER_TEXEL)?,
            float("CLIP_Y_OF_ROW_ZERO", target.clip_y.of_row_zero())?,
            rows("REC2020_FROM_SRGB", &rec2020_from_srgb.rows())?,
            rows("SRGB_FROM_REC2020", &srgb_from_rec2020.rows())?,
            rows("OKLAB_LMS_ROOTS_FROM_OKLAB", &OKLAB_LMS_ROOTS_FROM_OKLAB)?,
            rows("ORDERED_DITHER", &ordered_dither)?,
            rows(
                "LINEAR_REC2020_FROM_OKLAB_LMS",
                &linear_rec2020_from_oklab_lms,
            )?,
        ]);
    Ok(constants.map(|constant| constant.to_string()).collect())
}
