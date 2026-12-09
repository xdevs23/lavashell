// SPDX-License-Identifier: GPL-3.0-only
use super::geometry::OpPiece;
use super::{Packing, range_edges};
use crate::error::{CountedValue, GpuDrawError};
use crate::frame_inputs::ExternalSamplingKey;
use crate::glyph_pages::AtlasPage;
use crate::steps::{DrawRun, GeometryRun, ProgramSight, Shading, SightBlur};
use crate::word_space::narrow_to_f32;
use lavashell_draw::{
    AffineTransform, BlurPyramidPlan, DestinationBlur, DrawError, ErasedProgramCall, GeometryPass,
    GroupLayer, NonNegativeScalar, PixelRange, PlacedProgramCall, Placement, PrimitiveOp,
    UnitInterval,
};
use lavashell_draw_shaders::ProgramBrushing;
use lavashell_draw_shaders::records::{InstanceRecord, ProgramCallRecord};
use lavashell_draw_shaders::shader_codes::{BrushKind, ShaderCode, ShapeKind};
use std::ops::Range;

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn program_call(
        &mut self,
        call: &ErasedProgramCall,
        paint_from_local: AffineTransform,
    ) -> Result<u32, GpuDrawError> {
        if !self.programs.draws_program(call.program()) {
            return Err(DrawError::UnregisteredProgram {
                program: call.program(),
            }
            .into());
        }
        let words = &mut self.range().words;
        let parameters = words.push_bytes(call.parameters())?;
        let elements = words.push_bytes(call.elements())?;
        let element_floats = u32::try_from(call.elements().len().div_ceil(size_of::<f32>()))
            .map_err(GpuDrawError::range(CountedValue::FrameDataWords))?;
        let [m0, m1, m2, m3, m4, m5] = paint_from_local.inverse()?.matrix();
        let record = ProgramCallRecord {
            local_x: narrow_to_f32([m0, m2, m4, 0.0])?,
            local_y: narrow_to_f32([m1, m3, m5, 0.0])?,
            data: [parameters, elements, element_floats, 0],
        };
        words.push(&record)
    }

    pub(super) fn sight_run(
        &mut self,
        op: &PrimitiveOp,
        call: &PlacedProgramCall,
        reach: NonNegativeScalar,
        blur: Option<DestinationBlur>,
        geometry: &GeometryPass,
        pieces: Vec<OpPiece<Sampling>>,
    ) -> Result<Option<GeometryRun<Sampling>>, GpuDrawError> {
        let Some(visible) = op.visible_bounds() else {
            return Ok(None);
        };
        let Some(drawn) =
            (visible.intersect(geometry.scissor())).and_then(|area| area.pixel_range(self.extent))
        else {
            return Ok(None);
        };
        let Some(written) = visible.grown(reach)?.pixel_range(self.extent) else {
            return Ok(None);
        };
        if pieces.is_empty() {
            return Ok(None);
        }
        let (read, blur) = match blur {
            Some(blur) => {
                let plan = BlurPyramidPlan::plan(blur.sigma, blur.edge, self.extent)?;
                let job = self.blur(plan, &written)?;
                let blurred_over =
                    self.layer_over(&written, GroupLayer::Isolated, UnitInterval::ONE)?;
                (job.read.clone(), Some(SightBlur { job, blurred_over }))
            }
            None => (written, None),
        };
        let fades = self.fades_read_through(geometry.enclosing_groups(), &read)?;
        let runs = (pieces.into_iter())
            .map(|piece| {
                let instances = self.order(piece.range, piece.instances)?;
                Ok(self.program_draw(call.call(), piece.mask, instances, &drawn))
            })
            .collect::<Result<_, GpuDrawError>>()?;
        Ok(Some(GeometryRun::Program {
            sight: ProgramSight { fades, read, blur },
            runs,
        }))
    }

    pub(super) fn filter_run(
        &mut self,
        call: &ErasedProgramCall,
        bounds: &PixelRange,
    ) -> Result<DrawRun<Sampling>, GpuDrawError> {
        let record = InstanceRecord {
            quad: narrow_to_f32(range_edges(bounds))?,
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
    ) -> DrawRun<Sampling> {
        let brushing = mask.map_or(ProgramBrushing::Shape, |_| ProgramBrushing::GlyphMask);
        let route = brushing.route(self.dual_source);
        DrawRun {
            shading: Shading::Program(call.program(), brushing),
            mode: brushing.blend(),
            route,
            instances,
            reads: route.reads_destination().then(|| drawn.clone()),
            scissor: drawn.clone(),
            mask,
            image: None,
        }
    }
}
