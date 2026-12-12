// SPDX-License-Identifier: GPL-3.0-only
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::packing::needs::PieceNeeds;
use crate::packing::outlines::PackedClip;
use crate::packing::{Packing, premultiplied_in};
use crate::steps::ImageTexture;
use crate::word_space::narrow_to_f32;
use lavashell_draw::{AffineTransform, Brush, Paint, PrimitiveOp, PrimitivePaint, UnitInterval};
use lavashell_draw_shaders::ShaderFeature;
use lavashell_draw_shaders::records::InstanceRecord;
use lavashell_draw_shaders::shader_codes::{BrushKind, ShaderCode};

pub(in crate::packing) struct InstanceTemplate<Sampling> {
    pub(in crate::packing) record: InstanceRecord,
    pub(in crate::packing) image: Option<ImageTexture<Sampling>>,
    pub(in crate::packing) paint_needs: PieceNeeds,
    pub(in crate::packing) needs: PieceNeeds,
}

pub(in crate::packing) struct PackedPaint<Sampling> {
    pub(in crate::packing) paint: [u32; 4],
    pub(in crate::packing) color: [f32; 4],
    pub(in crate::packing) from_local: AffineTransform,
    pub(in crate::packing) image: Option<ImageTexture<Sampling>>,
    pub(in crate::packing) needs: PieceNeeds,
}

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    fn packed_paint(&mut self, op: &PrimitiveOp) -> Result<PackedPaint<Sampling>, GpuDrawError> {
        let paint_from_local = op.paint_from_local();
        Ok(match op.paint() {
            PrimitivePaint::Brushed(Paint {
                brush: Brush::Solid(color),
                ..
            }) => PackedPaint {
                paint: [BrushKind::Solid.code(), 0, 0, 0],
                color: premultiplied_in(*color, self.working_space)?,
                from_local: paint_from_local,
                image: None,
                needs: PieceNeeds::default(),
            },
            PrimitivePaint::Brushed(Paint {
                brush: Brush::Gradient(spec),
                ..
            }) => {
                if let Some(ramp) = self.try_ramp_paint(op, spec, paint_from_local)? {
                    ramp
                } else {
                    PackedPaint {
                        paint: [BrushKind::Gradient.code(), self.gradient(spec)?, 0, 0],
                        color: [0.0; 4],
                        from_local: paint_from_local,
                        image: None,
                        needs: PieceNeeds::feature(ShaderFeature::Gradient),
                    }
                }
            }
            PrimitivePaint::Image(brush) => self.image(brush, paint_from_local)?,
            PrimitivePaint::Program(call) => PackedPaint {
                paint: [
                    BrushKind::Program.code(),
                    self.program_call(call.call(), paint_from_local)?,
                    0,
                    0,
                ],
                color: [0.0; 4],
                from_local: paint_from_local,
                image: None,
                needs: PieceNeeds::default(),
            },
        })
    }

    pub(in crate::packing) fn instance_template(
        &mut self,
        op: &PrimitiveOp,
        clip: PackedClip,
    ) -> Result<InstanceTemplate<Sampling>, GpuDrawError> {
        let packed = self.packed_paint(op)?;
        let [m0, m1, m2, m3, m4, m5] = packed.from_local.matrix();
        let opacity = op.group_opacity().map_or(1.0, UnitInterval::get);
        let record = InstanceRecord {
            quad: [0.0; 4],
            clip_bounds: clip.bounds,
            color: packed.color,
            shape: [0; 4],
            clips: clip.words,
            paint: packed.paint,
            paint_x: narrow_to_f32([m0, m2, m4, opacity])?,
            paint_y: narrow_to_f32([m1, m3, m5, 0.0])?,
            placement: self.placement(op.placement())?,
        };
        Ok(InstanceTemplate {
            record,
            image: packed.image,
            paint_needs: packed.needs,
            needs: clip.coverage_needs().and(packed.needs),
        })
    }
}
