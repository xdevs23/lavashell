// SPDX-License-Identifier: GPL-3.0-only
use super::geometry::OpPiece;
use super::{Packing, range_edges};
use crate::error::{CountedValue, VulkanDrawError};
use crate::glyph_pages::AtlasPage;
use crate::programs::ProgramBrushing;
use crate::records::{InstanceRecord, ProgramCallRecord, floats};
use crate::shader_codes::{BrushKind, ShaderCode, ShapeKind};
use crate::steps::{DrawRun, GeometryRun, ProgramSight, Shading, SightBlur};
use lavashell_draw::{
    AffineTransform, BlurPyramidPlan, DeviceProgramRead, DrawError, ErasedProgramCall,
    GeometryPass, GroupLayer, PixelRange, PlacedProgramCall, Placement, PrimitiveOp, UnitInterval,
};
use std::ops::Range;

impl Packing<'_> {
    pub(super) fn program_call(
        &mut self,
        call: &ErasedProgramCall,
        paint_from_local: AffineTransform,
    ) -> Result<u32, DrawError> {
        if !self.pipelines.draws_program(call.program()) {
            return Err(DrawError::UnregisteredProgram {
                program: call.program(),
            });
        }
        let words = &mut self.range().words;
        let parameters = words.push_bytes(call.parameters())?;
        let elements = words.push_bytes(call.elements())?;
        let element_floats = u32::try_from(call.elements().len().div_ceil(size_of::<f32>()))
            .map_err(VulkanDrawError::range(CountedValue::FrameDataWords))?;
        let [m0, m1, m2, m3, m4, m5] = paint_from_local.inverse()?.matrix();
        let record = ProgramCallRecord {
            local_x: floats([m0, m2, m4, 0.0])?,
            local_y: floats([m1, m3, m5, 0.0])?,
            data: [parameters, elements, element_floats, 0],
        };
        Ok(words.push(&record)?)
    }

    pub(super) fn program_run(
        &mut self,
        op: &PrimitiveOp,
        call: &PlacedProgramCall,
        geometry: &GeometryPass,
        pieces: Vec<OpPiece>,
    ) -> Result<Option<GeometryRun>, DrawError> {
        let scissor = geometry.scissor();
        let Some(visible) = op.visible_bounds() else {
            return Ok(None);
        };
        let Some(area) = visible.intersect(scissor) else {
            return Ok(None);
        };
        let Some(drawn) = area.pixel_range(self.extent) else {
            return Ok(None);
        };
        if pieces.is_empty() {
            return Ok(None);
        }
        let (read, blur) = match call.read() {
            DeviceProgramRead::Coverage => (drawn.clone(), None),
            DeviceProgramRead::Destination { reach, blur } => {
                let Some(written) = visible.grown(reach)?.pixel_range(self.extent) else {
                    return Ok(None);
                };
                match blur {
                    Some(blur) => {
                        let plan = BlurPyramidPlan::plan(blur.sigma, blur.edge, self.extent)?;
                        let job = self.blur(plan, &written)?;
                        let blurred_over =
                            self.layer_over(&written, GroupLayer::Isolated, UnitInterval::ONE)?;
                        (job.read.clone(), Some(SightBlur { job, blurred_over }))
                    }
                    None => (written, None),
                }
            }
        };
        let fades = self.fades_read_through(geometry.enclosing_groups(), &read)?;
        let runs = (pieces.into_iter())
            .map(|piece| {
                let instances = self.order(piece.range, piece.instances)?;
                Ok(self.program_draw(call.call(), piece.mask, instances, &drawn))
            })
            .collect::<Result<_, VulkanDrawError>>()?;
        Ok(Some(GeometryRun::Program {
            sight: ProgramSight { fades, read, blur },
            runs,
        }))
    }

    pub(super) fn filter_run(
        &mut self,
        call: &ErasedProgramCall,
        bounds: &PixelRange,
    ) -> Result<DrawRun, DrawError> {
        let record = InstanceRecord {
            quad: floats(range_edges(bounds))?,
            clip_bounds: [0.0; 4],
            color: [0.0; 4],
            shape: [ShapeKind::InsideClips.code(), 0, 0, 0],
            clips: [0; 4],
            paint: [
                BrushKind::Program.code(),
                self.program_call(call, AffineTransform::IDENTITY)?,
                0,
                0,
            ],
            paint_x: [1.0, 0.0, 0.0, 1.0],
            paint_y: [0.0, 1.0, 0.0, 0.0],
            placement: self.placement(Placement::ROOT)?,
        };
        let instances = self.push_instances([record])?;
        Ok(self.program_draw(call, None, instances, bounds))
    }

    fn program_draw(
        &self,
        call: &ErasedProgramCall,
        mask: Option<AtlasPage>,
        instances: Range<u32>,
        drawn: &PixelRange,
    ) -> DrawRun {
        let brushing = mask.map_or(ProgramBrushing::Shape, |_| ProgramBrushing::GlyphMask);
        let route = brushing.route(self.pipelines.dual_source);
        DrawRun {
            shading: Shading::Program(call.program(), brushing),
            mode: ProgramBrushing::BLEND,
            route,
            instances,
            reads: route.reads_destination().then(|| drawn.clone()),
            scissor: drawn.clone(),
            mask,
            image: None,
        }
    }
}
