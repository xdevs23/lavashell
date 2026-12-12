// SPDX-License-Identifier: GPL-3.0-only
use crate::programs::{
    VS_GLYPH_ENTRY, VS_GLYPH_RAMP_ENTRY, VS_INDEXED_ENTRY, VS_LAYER_ENTRY, VS_RAMP_ENTRY,
    VS_SHAPE_ENTRY,
};
use crate::shader_groups::{ShaderFeature, ShaderFeatures};
use lavashell_enum_values::FlagSet;
use std::fmt;

struct FragmentInterface {
    has_clips: bool,
    has_gradient: bool,
}

#[derive(Clone, Copy)]
struct VaryingField {
    flat: bool,
    name: &'static str,
    wgsl_type: &'static str,
}

const BASE_FIELDS: &[VaryingField] = &[
    VaryingField {
        flat: true,
        name: "offset_opacity_clip",
        wgsl_type: "vec4<f32>",
    },
    VaryingField {
        flat: true,
        name: "shape",
        wgsl_type: "vec4<u32>",
    },
    VaryingField {
        flat: true,
        name: "box_clip_bounds",
        wgsl_type: "vec4<f32>",
    },
];

const COLOR_FIELD: VaryingField = VaryingField {
    flat: true,
    name: "color",
    wgsl_type: "vec4<f32>",
};

const SOLID_SHAPE_FIELDS: &[VaryingField] = &[COLOR_FIELD];

const GRADIENT_SHAPE_FIELDS: &[VaryingField] = &[
    COLOR_FIELD,
    VaryingField {
        flat: true,
        name: "paint",
        wgsl_type: "vec2<u32>",
    },
    VaryingField {
        flat: false,
        name: "paint_at",
        wgsl_type: "vec2<f32>",
    },
];

const LAYER_FIELDS: &[VaryingField] = &[
    COLOR_FIELD,
    VaryingField {
        flat: true,
        name: "layer_mode",
        wgsl_type: "vec2<u32>",
    },
];

const RAMP_FIELDS: &[VaryingField] = &[
    COLOR_FIELD,
    VaryingField {
        flat: true,
        name: "ramp_mode",
        wgsl_type: "vec3<u32>",
    },
    VaryingField {
        flat: false,
        name: "paint_at",
        wgsl_type: "vec2<f32>",
    },
];

const INDEXED_FIELDS: &[VaryingField] = &[VaryingField {
    flat: true,
    name: "paint_index",
    wgsl_type: "vec2<u32>",
}];

const MASK_FIELDS: &[VaryingField] = &[
    VaryingField {
        flat: false,
        name: "mask_uv",
        wgsl_type: "vec2<f32>",
    },
    VaryingField {
        flat: true,
        name: "mask_bounds",
        wgsl_type: "vec4<f32>",
    },
];

const CLIP_FIELDS: &[VaryingField] = &[
    VaryingField {
        flat: true,
        name: "clips",
        wgsl_type: "vec4<u32>",
    },
    VaryingField {
        flat: true,
        name: "placement_clips",
        wgsl_type: "vec4<u32>",
    },
];

fn write_fragment_struct(
    out: &mut fmt::Formatter<'_>,
    struct_name: &str,
    extra: &[VaryingField],
    has_mask: bool,
    has_clips: bool,
) -> fmt::Result {
    writeln!(out, "struct {struct_name} {{")?;
    writeln!(out, "    @builtin(position) position: vec4<f32>,")?;
    let mask = if has_mask { MASK_FIELDS } else { &[] };
    let clips = if has_clips { CLIP_FIELDS } else { &[] };
    for (location, field) in BASE_FIELDS
        .iter()
        .chain(extra)
        .chain(mask)
        .chain(clips)
        .enumerate()
    {
        let interp = if field.flat {
            " @interpolate(flat)"
        } else {
            ""
        };
        writeln!(
            out,
            "    @location({location}){interp} {}: {},",
            field.name, field.wgsl_type
        )?;
    }
    writeln!(out, "}};\n")
}

fn write_mask_assigns(out: &mut fmt::Formatter<'_>) -> fmt::Result {
    writeln!(out, "    let mask = mask_vertex(v.shape, v.local_at);")?;
    writeln!(out, "    out.mask_uv = mask.uv;")?;
    writeln!(out, "    out.mask_bounds = mask.bounds;")
}

fn write_clip_assigns(out: &mut fmt::Formatter<'_>, has_clips: bool) -> fmt::Result {
    if has_clips {
        writeln!(out, "    out.clips = v.clips;")?;
        writeln!(out, "    out.placement_clips = v.placement_clips;")?;
    }
    Ok(())
}

fn write_vertex_header(
    out: &mut fmt::Formatter<'_>,
    entry_name: &str,
    struct_name: &str,
) -> fmt::Result {
    writeln!(out, "@vertex")?;
    writeln!(
        out,
        "fn {entry_name}(@builtin(vertex_index) corner: u32, @builtin(instance_index) drawn: u32) -> {struct_name} {{"
    )?;
    writeln!(out, "    let v = instance_vertex(corner, drawn);")?;
    writeln!(out, "    var out: {struct_name};")?;
    writeln!(out, "    out.position = v.position;")?;
    writeln!(out, "    out.offset_opacity_clip = v.offset_opacity_clip;")?;
    writeln!(out, "    out.shape = v.shape;")?;
    writeln!(out, "    out.box_clip_bounds = v.box_clip_bounds;")
}

fn write_coverage_fn(
    out: &mut fmt::Formatter<'_>,
    fn_name: &str,
    struct_name: &str,
    has_clips: bool,
) -> fmt::Result {
    let clips = if has_clips {
        ", fragment.clips, fragment.placement_clips"
    } else {
        ""
    };
    writeln!(
        out,
        "fn {fn_name}(fragment: {struct_name}) -> f32 {{\n    \
         return clamp(pixel_coverage(CoverageInput(\n        \
             fragment.position.xy,\n        \
             fragment.offset_opacity_clip.xy,\n        \
             fragment.offset_opacity_clip.w != 0.0,\n        \
             fragment.shape,\n        \
             fragment.box_clip_bounds{clips},\n    \
         )), 0.0, 1.0);\n\
         }}\n"
    )
}

impl FragmentInterface {
    fn write_coverage_input(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(out, "struct CoverageInput {{")?;
        writeln!(out, "    position: vec2<f32>,")?;
        writeln!(out, "    offset: vec2<f32>,")?;
        writeln!(out, "    has_box_clip: bool,")?;
        writeln!(out, "    shape: vec4<u32>,")?;
        writeln!(out, "    box_clip_bounds: vec4<f32>,")?;
        if self.has_clips {
            writeln!(out, "    clips: vec4<u32>,")?;
            writeln!(out, "    placement_clips: vec4<u32>,")?;
        }
        writeln!(out, "}};\n")?;
        writeln!(
            out,
            "fn make_regions(input: CoverageInput, origin: vec2<f32>, device_origin: vec2<f32>) -> Regions {{"
        )?;
        if self.has_clips {
            writeln!(
                out,
                "    return Regions(input.shape, input.clips, input.placement_clips, origin, device_origin, mask_capacity(input.shape));"
            )?;
        } else {
            writeln!(
                out,
                "    return Regions(input.shape, vec4<u32>(0u), vec4<u32>(0u), origin, device_origin, mask_capacity(input.shape));"
            )?;
        }
        writeln!(out, "}}\n")
    }

    fn write_fragment_structs(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let shape_fields = if self.has_gradient {
            GRADIENT_SHAPE_FIELDS
        } else {
            SOLID_SHAPE_FIELDS
        };
        write_fragment_struct(out, "ShapeFragment", shape_fields, false, self.has_clips)?;
        write_fragment_struct(out, "GlyphFragment", shape_fields, true, self.has_clips)?;
        write_fragment_struct(out, "LayerFragment", LAYER_FIELDS, false, self.has_clips)?;
        write_fragment_struct(out, "RampFragment", RAMP_FIELDS, false, self.has_clips)?;
        write_fragment_struct(out, "GlyphRampFragment", RAMP_FIELDS, true, self.has_clips)?;
        write_fragment_struct(
            out,
            "IndexedFragment",
            INDEXED_FIELDS,
            false,
            self.has_clips,
        )
    }

    fn write_shape_paint_assigns(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(out, "    out.color = instance_color(v.index);")?;
        if self.has_gradient {
            writeln!(out, "    out.paint = instance_paint(v.index).xy;")?;
            writeln!(out, "    let paint_y = instance_paint_y(v.index);")?;
            writeln!(
                out,
                "    out.paint_at = vec2<f32>(dot(v.paint_x.xyz, v.local_at), dot(paint_y.xyz, v.local_at));"
            )?;
        }
        Ok(())
    }

    fn write_ramp_paint_assigns(out: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(out, "    out.color = instance_color(v.index);")?;
        writeln!(out, "    out.ramp_mode = instance_paint(v.index).xyz;")?;
        writeln!(out, "    let paint_y = instance_paint_y(v.index);")?;
        writeln!(
            out,
            "    out.paint_at = vec2<f32>(dot(v.paint_x.xyz, v.local_at), dot(paint_y.xyz, v.local_at));"
        )
    }

    fn write_vertex_entries(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_vertex_header(out, VS_SHAPE_ENTRY, "ShapeFragment")?;
        self.write_shape_paint_assigns(out)?;
        write_clip_assigns(out, self.has_clips)?;
        writeln!(out, "    return out;\n}}\n")?;

        write_vertex_header(out, VS_GLYPH_ENTRY, "GlyphFragment")?;
        self.write_shape_paint_assigns(out)?;
        write_mask_assigns(out)?;
        write_clip_assigns(out, self.has_clips)?;
        writeln!(out, "    return out;\n}}\n")?;

        write_vertex_header(out, VS_LAYER_ENTRY, "LayerFragment")?;
        writeln!(out, "    out.color = instance_color(v.index);")?;
        writeln!(out, "    out.layer_mode = instance_paint(v.index).zw;")?;
        write_clip_assigns(out, self.has_clips)?;
        writeln!(out, "    return out;\n}}\n")?;

        write_vertex_header(out, VS_RAMP_ENTRY, "RampFragment")?;
        Self::write_ramp_paint_assigns(out)?;
        write_clip_assigns(out, self.has_clips)?;
        writeln!(out, "    return out;\n}}\n")?;

        write_vertex_header(out, VS_GLYPH_RAMP_ENTRY, "GlyphRampFragment")?;
        Self::write_ramp_paint_assigns(out)?;
        write_mask_assigns(out)?;
        write_clip_assigns(out, self.has_clips)?;
        writeln!(out, "    return out;\n}}\n")?;

        write_vertex_header(out, VS_INDEXED_ENTRY, "IndexedFragment")?;
        writeln!(
            out,
            "    out.paint_index = vec2<u32>(instance_paint(v.index).y, v.index);"
        )?;
        write_clip_assigns(out, self.has_clips)?;
        writeln!(out, "    return out;\n}}\n")
    }
}

impl fmt::Display for FragmentInterface {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_coverage_input(out)?;
        self.write_fragment_structs(out)?;
        self.write_vertex_entries(out)?;
        write_coverage_fn(out, "shape_coverage", "ShapeFragment", self.has_clips)?;
        write_coverage_fn(out, "glyph_coverage", "GlyphFragment", self.has_clips)?;
        write_coverage_fn(out, "layer_coverage", "LayerFragment", self.has_clips)?;
        write_coverage_fn(out, "ramp_coverage", "RampFragment", self.has_clips)?;
        write_coverage_fn(
            out,
            "glyph_ramp_coverage",
            "GlyphRampFragment",
            self.has_clips,
        )?;
        write_coverage_fn(out, "indexed_coverage", "IndexedFragment", self.has_clips)
    }
}

pub(crate) fn fragment_interface_wgsl(features: ShaderFeatures) -> String {
    FragmentInterface {
        has_clips: features.contains(ShaderFeature::Clips),
        has_gradient: features.contains(ShaderFeature::Gradient),
    }
    .to_string()
}
