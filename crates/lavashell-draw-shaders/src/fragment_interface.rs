// SPDX-License-Identifier: GPL-3.0-only
use crate::programs::{
    VS_GLYPH_ENTRY, VS_GLYPH_RAMP_ENTRY, VS_INDEXED_ENTRY, VS_LAYER_ENTRY, VS_RAMP_ENTRY,
    VS_SHAPE_ENTRY,
};
use crate::shader_groups::{ShaderFeature, ShaderFeatures};
use lavashell_enum_values::FlagSet;
use std::fmt;

struct FragmentInterface {
    mode: &'static CoverageMode,
    has_partial_coverage: bool,
    has_clips: bool,
    has_gradient: bool,
}

#[derive(Clone, Copy)]
struct VaryingField {
    flat: bool,
    name: &'static str,
    wgsl_type: &'static str,
}

struct CoverageMode {
    base: &'static [VaryingField],
    indexed_base: &'static [VaryingField],
    mask: &'static [VaryingField],
    layer: &'static [VaryingField],
    vertex_setup: &'static str,
    color_assign: &'static str,
    layer_assign: &'static str,
    layer_tint: &'static str,
    layer_group: &'static str,
    layer_opacity: &'static str,
    mask_extra_assign: &'static str,
    mask_call_args: &'static str,
    indexed_extra_assign: &'static str,
}

const OFFSET_OPACITY_CLIP_FIELD: VaryingField = VaryingField {
    flat: true,
    name: "offset_opacity_clip",
    wgsl_type: "vec4<f32>",
};

const SHAPE_FIELD: VaryingField = VaryingField {
    flat: true,
    name: "shape",
    wgsl_type: "vec4<u32>",
};

const COLOR_FIELD: VaryingField = VaryingField {
    flat: true,
    name: "color",
    wgsl_type: "vec4<f32>",
};

const MASK_UV_FIELD: VaryingField = VaryingField {
    flat: false,
    name: "mask_uv",
    wgsl_type: "vec2<f32>",
};

const MASK_BOUNDS_FIELD: VaryingField = VaryingField {
    flat: true,
    name: "mask_bounds",
    wgsl_type: "vec4<f32>",
};

const BASE_FIELDS: &[VaryingField] = &[
    OFFSET_OPACITY_CLIP_FIELD,
    SHAPE_FIELD,
    VaryingField {
        flat: true,
        name: "box_clip_bounds",
        wgsl_type: "vec4<f32>",
    },
];

const FULL_COVER_INDEXED_BASE_FIELDS: &[VaryingField] = &[OFFSET_OPACITY_CLIP_FIELD, SHAPE_FIELD];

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

const FULL_COVER_LAYER_FIELDS: &[VaryingField] = &[
    COLOR_FIELD,
    VaryingField {
        flat: true,
        name: "layer_meta",
        wgsl_type: "vec4<u32>",
    },
];

const RAMP_FIELDS: &[VaryingField] = &[
    COLOR_FIELD,
    VaryingField {
        flat: true,
        name: "ramp_mode",
        wgsl_type: "vec2<u32>",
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

const MASK_FIELDS: &[VaryingField] = &[MASK_UV_FIELD, MASK_BOUNDS_FIELD];

const FULL_COVER_MASK_FIELDS: &[VaryingField] = &[
    MASK_UV_FIELD,
    MASK_BOUNDS_FIELD,
    VaryingField {
        flat: true,
        name: "mask_meta",
        wgsl_type: "vec4<u32>",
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

const FULL_COVER_MODE: CoverageMode = CoverageMode {
    base: &[],
    indexed_base: FULL_COVER_INDEXED_BASE_FIELDS,
    mask: FULL_COVER_MASK_FIELDS,
    layer: FULL_COVER_LAYER_FIELDS,
    vertex_setup: "    let v = quad_vertex(corner, drawn);\n",
    color_assign: "    out.color = instance_color(v.index) * v.paint_x.w;\n",
    layer_assign: "    let mode = instance_paint(v.index).zw;\n    \
         out.layer_meta = vec4<u32>(mode.x, mode.y, bitcast<u32>(v.paint_x.w), 0u);\n",
    layer_tint: "fragment.layer_meta.x",
    layer_group: "fragment.layer_meta.y",
    layer_opacity: "bitcast<f32>(fragment.layer_meta.z)",
    mask_extra_assign: "    let texel_offset = bitcast<vec2<i32>>(v.shape.yz) - v.placement.offset.xy;\n    \
         out.mask_meta = vec4<u32>(v.shape.w, bitcast<u32>(texel_offset.x), bitcast<u32>(texel_offset.y), 0u);\n",
    mask_call_args: "        fragment.mask_meta.x,\n        \
         bitcast<vec2<i32>>(fragment.mask_meta.yz),\n        \
         pixel_of(fragment.position),\n",
    indexed_extra_assign: "    out.offset_opacity_clip = vec4<f32>(vec2<f32>(v.placement.offset.xy), v.paint_x.w, 0.0);\n    \
         out.shape = v.shape;\n",
};

const PARTIAL_COVERAGE_MODE: CoverageMode = CoverageMode {
    base: BASE_FIELDS,
    indexed_base: BASE_FIELDS,
    mask: MASK_FIELDS,
    layer: LAYER_FIELDS,
    vertex_setup: "    let v = instance_vertex(corner, drawn);\n",
    color_assign: "    out.color = instance_color(v.index);\n",
    layer_assign: "    out.layer_mode = instance_paint(v.index).zw;\n",
    layer_tint: "fragment.layer_mode.x",
    layer_group: "fragment.layer_mode.y",
    layer_opacity: "fragment.offset_opacity_clip.z",
    mask_extra_assign: "",
    mask_call_args: "        fragment.shape.w,\n        \
         bitcast<vec2<i32>>(fragment.shape.yz),\n        \
         vec2<i32>(floor(local_position(fragment.position, fragment.offset_opacity_clip.xy))),\n",
    indexed_extra_assign: "",
};

fn write_fragment_struct(
    out: &mut fmt::Formatter<'_>,
    struct_name: &str,
    base: &[VaryingField],
    extra: &[VaryingField],
    mask: &[VaryingField],
    has_clips: bool,
) -> fmt::Result {
    writeln!(out, "struct {struct_name} {{")?;
    writeln!(out, "    @builtin(position) position: vec4<f32>,")?;
    let clips = if has_clips { CLIP_FIELDS } else { &[] };
    for (location, field) in base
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

fn write_clip_assigns(out: &mut fmt::Formatter<'_>, has_clips: bool) -> fmt::Result {
    if has_clips {
        writeln!(out, "    out.clips = v.clips;")?;
        writeln!(out, "    out.placement_clips = v.placement_clips;")?;
    }
    Ok(())
}

impl FragmentInterface {
    fn write_vertex_header(
        &self,
        out: &mut fmt::Formatter<'_>,
        entry_name: &str,
        struct_name: &str,
    ) -> fmt::Result {
        writeln!(out, "@vertex")?;
        writeln!(
            out,
            "fn {entry_name}(@builtin(vertex_index) corner: u32, @builtin(instance_index) drawn: u32) -> {struct_name} {{"
        )?;
        write!(out, "{}", self.mode.vertex_setup)?;
        writeln!(out, "    var out: {struct_name};")?;
        writeln!(out, "    out.position = v.position;")?;
        for field in self.mode.base {
            writeln!(out, "    out.{0} = v.{0};", field.name)?;
        }
        Ok(())
    }

    fn write_mask_assigns(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(out, "    let mask = mask_vertex(v.shape, v.local_at);")?;
        writeln!(out, "    out.mask_uv = mask.uv;")?;
        writeln!(out, "    out.mask_bounds = mask.bounds;")?;
        write!(out, "{}", self.mode.mask_extra_assign)
    }

    fn write_coverage_input(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.has_partial_coverage {
            return Ok(());
        }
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
        let clip_args = if self.has_clips {
            "input.clips, input.placement_clips"
        } else {
            "vec4<u32>(0u), vec4<u32>(0u)"
        };
        writeln!(
            out,
            "    return Regions(input.shape, {clip_args}, origin, device_origin, mask_capacity(input.shape));\n}}\n"
        )
    }

    fn write_fragment_structs(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let shape_fields = if self.has_gradient {
            GRADIENT_SHAPE_FIELDS
        } else {
            SOLID_SHAPE_FIELDS
        };
        let empty: &[VaryingField] = &[];
        let specs = [
            ("ShapeFragment", self.mode.base, shape_fields, empty),
            (
                "GlyphFragment",
                self.mode.base,
                shape_fields,
                self.mode.mask,
            ),
            ("LayerFragment", self.mode.base, self.mode.layer, empty),
            ("RampFragment", self.mode.base, RAMP_FIELDS, empty),
            (
                "GlyphRampFragment",
                self.mode.base,
                RAMP_FIELDS,
                self.mode.mask,
            ),
            (
                "IndexedFragment",
                self.mode.indexed_base,
                INDEXED_FIELDS,
                empty,
            ),
        ];
        for (name, struct_base, extra, mask) in specs {
            write_fragment_struct(out, name, struct_base, extra, mask, self.has_clips)?;
        }
        Ok(())
    }

    fn write_shape_paint_assigns(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}", self.mode.color_assign)?;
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
        writeln!(
            out,
            "    out.color = vec4<f32>(instance_color(v.index).xyz, v.paint_x.w);"
        )?;
        writeln!(out, "    out.ramp_mode = instance_paint(v.index).yz;")?;
        writeln!(out, "    let paint_y = instance_paint_y(v.index);")?;
        writeln!(
            out,
            "    out.paint_at = vec2<f32>(dot(v.paint_x.xyz, v.local_at), dot(paint_y.xyz, v.local_at));"
        )
    }

    fn write_vertex_entries(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_vertex_header(out, VS_SHAPE_ENTRY, "ShapeFragment")?;
        self.write_shape_paint_assigns(out)?;
        write_clip_assigns(out, self.has_clips)?;
        writeln!(out, "    return out;\n}}\n")?;

        self.write_vertex_header(out, VS_GLYPH_ENTRY, "GlyphFragment")?;
        self.write_shape_paint_assigns(out)?;
        self.write_mask_assigns(out)?;
        write_clip_assigns(out, self.has_clips)?;
        writeln!(out, "    return out;\n}}\n")?;

        self.write_vertex_header(out, VS_LAYER_ENTRY, "LayerFragment")?;
        writeln!(out, "    out.color = instance_color(v.index);")?;
        write!(out, "{}", self.mode.layer_assign)?;
        write_clip_assigns(out, self.has_clips)?;
        writeln!(out, "    return out;\n}}\n")?;

        self.write_vertex_header(out, VS_RAMP_ENTRY, "RampFragment")?;
        Self::write_ramp_paint_assigns(out)?;
        write_clip_assigns(out, self.has_clips)?;
        writeln!(out, "    return out;\n}}\n")?;

        self.write_vertex_header(out, VS_GLYPH_RAMP_ENTRY, "GlyphRampFragment")?;
        Self::write_ramp_paint_assigns(out)?;
        self.write_mask_assigns(out)?;
        write_clip_assigns(out, self.has_clips)?;
        writeln!(out, "    return out;\n}}\n")?;

        self.write_vertex_header(out, VS_INDEXED_ENTRY, "IndexedFragment")?;
        write!(out, "{}", self.mode.indexed_extra_assign)?;
        writeln!(
            out,
            "    out.paint_index = vec2<u32>(instance_paint(v.index).y, v.index);"
        )?;
        write_clip_assigns(out, self.has_clips)?;
        writeln!(out, "    return out;\n}}\n")
    }

    fn write_layer_accessors(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            out,
            "fn layer_tint_mode(fragment: LayerFragment) -> u32 {{\n    return {};\n}}\n\n\
             fn layer_group_mode(fragment: LayerFragment) -> u32 {{\n    return {};\n}}\n\n\
             fn layer_opacity(fragment: LayerFragment) -> f32 {{\n    return {};\n}}\n",
            self.mode.layer_tint, self.mode.layer_group, self.mode.layer_opacity
        )
    }

    fn write_mask_coverage_fn(
        &self,
        out: &mut fmt::Formatter<'_>,
        fn_name: &str,
        struct_name: &str,
    ) -> fmt::Result {
        writeln!(
            out,
            "fn {fn_name}(fragment: {struct_name}) -> vec4<f32> {{\n    \
             return mask_coverage_at(\n{}\
                 fragment.mask_uv,\n        \
                 fragment.mask_bounds,\n    \
             );\n\
             }}\n",
            self.mode.mask_call_args
        )
    }

    fn write_coverage_fn(
        &self,
        out: &mut fmt::Formatter<'_>,
        fn_name: &str,
        struct_name: &str,
    ) -> fmt::Result {
        if !self.has_partial_coverage {
            return writeln!(
                out,
                "fn {fn_name}(fragment: {struct_name}) -> f32 {{\n    return 1.0;\n}}\n"
            );
        }
        let clips = if self.has_clips {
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
}

impl fmt::Display for FragmentInterface {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_coverage_input(out)?;
        self.write_fragment_structs(out)?;
        self.write_vertex_entries(out)?;
        self.write_layer_accessors(out)?;
        self.write_mask_coverage_fn(out, "glyph_mask_coverage", "GlyphFragment")?;
        self.write_mask_coverage_fn(out, "glyph_ramp_mask_coverage", "GlyphRampFragment")?;
        for (fn_name, struct_name) in [
            ("shape_coverage", "ShapeFragment"),
            ("glyph_coverage", "GlyphFragment"),
            ("layer_coverage", "LayerFragment"),
            ("ramp_coverage", "RampFragment"),
            ("glyph_ramp_coverage", "GlyphRampFragment"),
            ("indexed_coverage", "IndexedFragment"),
        ] {
            self.write_coverage_fn(out, fn_name, struct_name)?;
        }
        Ok(())
    }
}

pub(crate) fn fragment_interface_wgsl(features: ShaderFeatures) -> String {
    let has_partial_coverage = features.contains(ShaderFeature::PartialCoverage);
    FragmentInterface {
        mode: if has_partial_coverage {
            &PARTIAL_COVERAGE_MODE
        } else {
            &FULL_COVER_MODE
        },
        has_partial_coverage,
        has_clips: features.contains(ShaderFeature::Clips),
        has_gradient: features.contains(ShaderFeature::Gradient),
    }
    .to_string()
}
