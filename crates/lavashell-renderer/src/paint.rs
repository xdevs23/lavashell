// SPDX-License-Identifier: GPL-3.0-only
mod configuration;
mod scene_image;
mod stream;
#[cfg(test)]
mod tests;

use crate::decoded_images::DecodedImages;
use crate::failure::Failures;
use crate::plan::LeafRecorder;
use crate::shader_fills::ShaderFills;
use crate::source_filters::SourceFilters;
use crate::text::{TextConfiguration, TextDestination, TextPainting, TextRendering};
use crate::{Error, Fonts, SceneFrame};
use lavashell_core::prelude::{Color, Rect};
use lavashell_core::scene::Affine;
use lavashell_core::scene::tree::Presented;
use lavashell_core::surface::{PerSurface, SurfaceId};
use lavashell_draw::{
    Clip, ClipShape, ClipSide, ExecutionPlan, FillRule, FramePlanner, FrameSession, LeafDraft,
    PathData, PixelExtent, PixelRect, ProgramLayer,
};
use lavashell_store::Store;
use std::cell::RefCell;
use std::sync::Arc;
pub(crate) use stream::MissingStreamFrame;
pub use stream::{StreamFrames, StreamRejection, UnsampledFormat};

#[derive(Clone, Copy)]
pub struct SurfaceFrame<'a> {
    pub surface: SurfaceId,
    pub tree: Presented<'a>,
    pub extent: PixelExtent,
    pub dp_to_output: Affine,
    pub damage: Option<Rect>,
    pub clear: Color,
    pub outline: Option<&'a Arc<PathData>>,
    pub scene: Option<&'a SceneFrame>,
    pub streams: &'a StreamFrames,
    pub sequence: u64,
}

pub struct Painter {
    session: FrameSession,
    planner: FramePlanner,
    pub(crate) effect_registry: crate::effect_registry::EffectRegistry,
    source_filters: SourceFilters,
    shader_fills: ShaderFills,
    text: TextPainting,
    images: DecodedImages,
    pub(crate) effect_planner: crate::effect_registry::EffectPlanner,
    pub(crate) packet_cache: crate::packet_cache::PacketCache,
    pub(crate) gpu_timing: crate::gpu_timing::GpuTiming,
    pub(crate) failures: Failures,
    pub(crate) paint_configuration: configuration::Configuration,
}

impl Painter {
    pub fn new(registered: &Store, fonts: &Fonts, text: TextConfiguration) -> Result<Self, Error> {
        let failures = Failures::default();
        let programs = ProgramLayer::registered_in(registered).map_err(Error::ReadPrograms)?;
        Ok(Self {
            session: FrameSession::default(),
            planner: FramePlanner::default(),
            source_filters: SourceFilters::registered_in(registered, &programs)?,
            shader_fills: ShaderFills::registered_in(registered, &programs)?,
            effect_registry: crate::effect_registry::EffectRegistry::registered_in(
                registered, programs,
            )?,
            text: TextPainting::new(fonts, failures.clone(), text)?,
            images: DecodedImages::default(),
            effect_planner: crate::effect_registry::EffectPlanner::default(),
            packet_cache: crate::packet_cache::PacketCache::new(),
            gpu_timing: crate::gpu_timing::GpuTiming::default(),
            failures,
            paint_configuration: configuration::Configuration::default(),
        })
    }

    pub fn set_text_rendering(&mut self, rendering: TextRendering, destination: TextDestination) {
        let configuration = TextConfiguration {
            rendering,
            destination,
        };
        if self.text.configure(configuration) {
            self.invalidate_paint_configuration();
        }
    }

    #[must_use]
    pub const fn text_rendering(&self) -> TextRendering {
        self.text.configuration().rendering
    }

    pub fn retire_gpu_resources(&mut self) {
        self.paint_configuration.clear();
        self.clear_packet_cache();
    }

    pub fn forget_surface(&mut self, surface: SurfaceId) {
        let per_surface: [&mut dyn PerSurface; 3] = [
            &mut self.effect_planner,
            &mut self.gpu_timing,
            &mut self.paint_configuration,
        ];
        for state in per_surface {
            state.forget_surface(surface);
        }
        self.packet_cache.forget_surface(surface);
        self.text.forget_surface(surface);
    }

    pub fn paint_surface(
        &mut self,
        frame: SurfaceFrame<'_>,
        plan: &mut ExecutionPlan,
    ) -> Result<(), Error> {
        self.text.start_frame(frame.surface);
        self.images.forget_dropped();
        let dp_to_output =
            crate::bridge::transform(frame.dp_to_output).map_err(Error::OutputTransform)?;
        let clear = crate::bridge::working_color(frame.clear).map_err(Error::ClearColor)?;
        let repainted = if self.paint_configuration.needs_reconstruction(frame.surface) {
            Some(PixelRect::from_extent(frame.extent))
        } else {
            crate::damage::repainted_pixels(frame.damage, dp_to_output, frame.extent)
                .map_err(Error::Damage)?
        };
        let unmeasurable = RefCell::new(Vec::new());
        let recorder = LeafRecorder {
            surface: frame.surface,
            failures: &self.failures,
            streams: frame.streams,
            effects: &self.effect_registry,
            source_filters: &self.source_filters,
            shader_fills: &self.shader_fills,
            text: &self.text,
            images: &self.images,
            planned: self.effect_planner.planned(frame.surface),
            unmeasurable: &unmeasurable,
        };
        let steps = crate::plan::plan(
            recorder,
            frame.tree,
            frame.dp_to_output,
            &mut self.packet_cache,
        );
        let mut draft = self.session.begin(frame.extent);
        draft.clear(clear);
        match repainted {
            Some(area) => draft.set_damage(area),
            None => draft.set_nothing_damaged(),
        }
        let mut scene = Ok(());
        let mut painted = |inside: &mut LeafDraft| {
            if let Some(shown) = frame.scene {
                scene = scene_image::record(shown, frame.extent, dp_to_output, inside);
            }
            recorder.record_steps(&steps, inside);
        };
        let outlined = |surface: &mut LeafDraft| {
            surface.transformed(dp_to_output, |surface| match frame.outline {
                Some(outline) => surface.clipped(outline_clip(outline), &mut painted),
                None => painted(surface),
            });
        };
        if let Some(label) = (self.gpu_timing)
            .frame_label(frame.surface, frame.sequence)
            .map_err(Error::NumberTimingLabel)?
        {
            draft.time_whole_frame(label);
        }
        draft.draw(outlined);
        self.effect_planner
            .mark_unmeasurable(unmeasurable.into_inner());
        scene.map_err(Error::SceneImage)?;
        (self.planner)
            .plan_into(draft.finish_borrowed(), plan)
            .map_err(Error::Plan)?;
        self.packet_cache.stats.damaged_pixels +=
            crate::damage::pixel_count(plan.scissor(), frame.extent);
        self.paint_configuration.painted(frame.surface);
        Ok(())
    }
}

fn outline_clip(outline: &Arc<PathData>) -> Clip {
    Clip {
        shape: ClipShape::Path {
            path: Arc::clone(outline),
            rule: FillRule::EvenOdd,
        },
        side: ClipSide::Inside,
    }
}
