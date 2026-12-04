// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::{BlendRoute, DualSourceBlending};
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use crate::external_layouts::{
    EXTERNAL_PAIR, ExternalBuild, ExternalLayouts, ExternalRoute, ExternalSet,
};
use crate::output_encode::OutputTexels;
use crate::program_modules::{PipelineShape, ProgramModules, ProgramWords, ValidatedProgram};
use crate::programs::{
    BlurStep, Brushing, COPY_ENTRY, DECODE_ENTRY, ENCODE_ENTRY, HALVE_LEVEL_ENTRY,
    PLACE_LEVEL_ENTRY, Program, ProgramBrushing, ShaderProgram,
};
use crate::records::{
    BlurConstants, DecodeConstants, DrawConstants, EncodeConstants, LevelConstants,
};
use crate::steps::Shading;
use crate::texture_sets::{TextureSet, TextureSets};
use lavashell_draw::{DrawError, ProgramId, ProgramLayer, RegisteredProgram};
use lavashell_enum_values::FlagSet;
use lavashell_vulkan::{
    AttachmentLayout, AttachmentLoad, ColorAttachment, ColorFormat, DescriptorBinding,
    DescriptorKind, DescriptorSetLayout, Device, GraphicsPipeline, PipelineCache, PipelineLayout,
    PushConstantRange, RenderPass, ShaderStage, ShaderStages,
};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::num::NonZeroU32;
use std::sync::Arc;

pub(crate) const WORKING_FORMAT: ColorFormat = ColorFormat::R16G16B16A16Sfloat;
pub(crate) const BLUR_FORMAT: ColorFormat = ColorFormat::R32G32B32A32Sfloat;
pub(crate) const LEVEL_FORMAT: ColorFormat = ColorFormat::R32G32B32A32Sfloat;

pub(crate) const LAYER_BINDING: u32 = 0;
pub(crate) const DESTINATION_BINDING: u32 = 1;
pub(crate) const MASK_BINDING: u32 = 2;
pub(crate) const IMAGE_BINDING: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PipelineKey {
    Draw(Brushing, BlendRoute),
    Program(ProgramId, ProgramBrushing),
    External(ExternalRoute),
    Blur(BlurStep),
    Encode(OutputTexels),
    Decode,
    Copy,
    HalveLevel,
    PlaceLevel,
}

pub(crate) struct SetLayouts {
    pub(crate) frame: Arc<DescriptorSetLayout>,
    pub(crate) textures: TextureSets<Arc<DescriptorSetLayout>>,
    pub(crate) blur: Arc<DescriptorSetLayout>,
}

pub(crate) struct RenderPasses {
    pub(crate) loading: Arc<RenderPass>,
    pub(crate) clearing: Arc<RenderPass>,
}

struct DrawLayouts {
    untextured: Arc<PipelineLayout>,
    textured: TextureSets<Arc<PipelineLayout>>,
}

struct PipelineLayouts {
    draws: DrawLayouts,
    blur: Arc<PipelineLayout>,
    encode: Arc<PipelineLayout>,
    decode: Arc<PipelineLayout>,
    copy: Arc<PipelineLayout>,
    levels: Arc<PipelineLayout>,
}

pub(crate) struct Pipelines {
    cache: Arc<PipelineCache>,
    pub(crate) sets: SetLayouts,
    pub(crate) working: RenderPasses,
    pub(crate) blur_pass: Arc<RenderPass>,
    pub(crate) level_pass: Arc<RenderPass>,
    pub(crate) dual_source: DualSourceBlending,
    draw_constants: Vec<PushConstantRange>,
    layouts: PipelineLayouts,
    external: ExternalLayouts,
    registered: HashMap<ProgramId, Arc<ValidatedProgram>>,
    modules: HashMap<ShaderProgram, ProgramModules>,
    built: HashMap<PipelineKey, Arc<GraphicsPipeline>>,
}

impl PipelineKey {
    pub(crate) const fn of_run(shading: Shading, route: BlendRoute) -> Self {
        match shading {
            Shading::Built(brushing) => Self::Draw(brushing, route),
            Shading::Program(program, brushing) => Self::Program(program, brushing),
            Shading::External(brushing, sampling) => Self::External((brushing, sampling, route)),
        }
    }

    const fn program(self) -> ShaderProgram {
        match self {
            Self::Draw(..) => ShaderProgram::Draw,
            Self::Program(program, _) => ShaderProgram::Registered(program),
            Self::External(_) => ShaderProgram::External,
            Self::Blur(_) => ShaderProgram::Blur,
            Self::Encode(_) => ShaderProgram::Encode,
            Self::Decode => ShaderProgram::Decode,
            Self::Copy => ShaderProgram::Copy,
            Self::HalveLevel | Self::PlaceLevel => ShaderProgram::Levels,
        }
    }

    fn fragment_entry(self, dual_source: DualSourceBlending) -> &'static str {
        match self {
            Self::Draw(brushing, route) => brushing.fragment_entry(route),
            Self::Program(_, brushing) => brushing.fragment_entry(brushing.route(dual_source)),
            Self::External((brushing, _, route)) => brushing.fragment_entry(route),
            Self::Blur(step) => step.fragment_entry(),
            Self::Encode(_) => ENCODE_ENTRY,
            Self::Decode => DECODE_ENTRY,
            Self::Copy => COPY_ENTRY,
            Self::HalveLevel => HALVE_LEVEL_ENTRY,
            Self::PlaceLevel => PLACE_LEVEL_ENTRY,
        }
    }
}

fn constant_bytes<Constants>() -> Result<NonZeroU32, VulkanDrawError> {
    let out_of_range = VulkanDrawError::range(CountedValue::BufferBytes);
    let bytes = u32::try_from(size_of::<Constants>()).map_err(&out_of_range)?;
    NonZeroU32::try_from(bytes).map_err(out_of_range)
}

impl SetLayouts {
    pub(crate) fn new(device: &Arc<Device>) -> Result<Self, VulkanDrawError> {
        let create = VulkanDrawError::at(BackendStep::CreatePipelines);
        let all_stages = ShaderStages::new(ShaderStage::ALL);
        let fragment = ShaderStages::new([ShaderStage::Fragment]);
        let binding = |binding, kind, stages| DescriptorBinding {
            binding,
            kind,
            stages,
        };
        let storage = |at| binding(at, DescriptorKind::StorageBuffer, all_stages);
        let sampled = |at| binding(at, DescriptorKind::SampledImage, fragment);
        let layout = |bindings: &[DescriptorBinding]| DescriptorSetLayout::new(device, bindings);
        Ok(Self {
            frame: layout(&[storage(0), storage(1), storage(2), storage(3)]).map_err(&create)?,
            textures: TextureSets::try_build(|set| {
                let bindings: Vec<_> = set.bindings().iter().copied().map(sampled).collect();
                layout(&bindings).map_err(&create)
            })?,
            blur: layout(&[
                sampled(0),
                binding(1, DescriptorKind::StorageBuffer, fragment),
            ])
            .map_err(&create)?,
        })
    }
}

fn render_pass(
    device: &Arc<Device>,
    format: ColorFormat,
    load: AttachmentLoad,
) -> Result<Arc<RenderPass>, VulkanDrawError> {
    let attachment = ColorAttachment {
        format,
        load,
        final_layout: AttachmentLayout::ColorAttachment,
    };
    RenderPass::new(device, attachment).map_err(VulkanDrawError::at(BackendStep::CreatePipelines))
}

fn fragment_layout<Constants>(
    device: &Arc<Device>,
    set: &Arc<DescriptorSetLayout>,
) -> Result<Arc<PipelineLayout>, VulkanDrawError> {
    PipelineLayout::new(
        device,
        vec![Arc::clone(set)],
        vec![PushConstantRange {
            stages: ShaderStages::new([ShaderStage::Fragment]),
            offset: 0,
            size: constant_bytes::<Constants>()?,
        }],
    )
    .map_err(VulkanDrawError::at(BackendStep::CreatePipelines))
}

impl DrawLayouts {
    fn new(
        device: &Arc<Device>,
        sets: &SetLayouts,
        constants: &[PushConstantRange],
    ) -> Result<Self, VulkanDrawError> {
        let layout = |textures: Option<&Arc<DescriptorSetLayout>>| {
            let set_layouts = std::iter::once(&sets.frame)
                .chain(textures)
                .map(Arc::clone)
                .collect();
            PipelineLayout::new(device, set_layouts, constants.to_vec())
                .map_err(VulkanDrawError::at(BackendStep::CreatePipelines))
        };
        Ok(Self {
            untextured: layout(None)?,
            textured: TextureSets::try_build(|set| layout(Some(&sets.textures[set])))?,
        })
    }

    fn of(&self, shading: Shading, route: BlendRoute) -> &Arc<PipelineLayout> {
        match TextureSet::of(shading, route) {
            Some(set) => &self.textured[set],
            None => &self.untextured,
        }
    }

    fn of_program(
        &self,
        program: ProgramId,
        brushing: ProgramBrushing,
        dual_source: DualSourceBlending,
    ) -> &Arc<PipelineLayout> {
        self.of(
            Shading::Program(program, brushing),
            brushing.route(dual_source),
        )
    }
}

impl PipelineLayouts {
    fn new(
        device: &Arc<Device>,
        sets: &SetLayouts,
        draw_constants: &[PushConstantRange],
    ) -> Result<Self, VulkanDrawError> {
        let layer = &sets.textures[TextureSet::Layer];
        Ok(Self {
            draws: DrawLayouts::new(device, sets, draw_constants)?,
            blur: fragment_layout::<BlurConstants>(device, &sets.blur)?,
            encode: fragment_layout::<EncodeConstants>(device, layer)?,
            decode: fragment_layout::<DecodeConstants>(device, layer)?,
            copy: PipelineLayout::new(device, vec![Arc::clone(layer)], Vec::new())
                .map_err(VulkanDrawError::at(BackendStep::CreatePipelines))?,
            levels: fragment_layout::<LevelConstants>(device, layer)?,
        })
    }
}

fn modules_of(
    cache: &PipelineCache,
    program: ShaderProgram,
    registered: &HashMap<ProgramId, Arc<ValidatedProgram>>,
) -> Result<ProgramModules, DrawError> {
    let words = match program {
        ShaderProgram::Draw => ProgramWords::Separate(Program::parse_draw()?),
        ShaderProgram::Blur => ProgramWords::Separate(Program::parse_blur()?),
        ShaderProgram::Encode => ProgramWords::Separate(Program::parse_encode()?),
        ShaderProgram::Decode => ProgramWords::Separate(Program::parse_decode()?),
        ShaderProgram::Copy => ProgramWords::Separate(Program::parse_copy()?),
        ShaderProgram::Levels => ProgramWords::Separate(Program::parse_levels()?),
        ShaderProgram::External => {
            ProgramWords::Combining(Program::parse_external()?, EXTERNAL_PAIR)
        }
        ShaderProgram::Registered(id) => ProgramWords::Validated(Arc::clone(
            (registered.get(&id)).ok_or(DrawError::UnregisteredProgram { program: id })?,
        )),
    };
    Ok(ProgramModules::new(cache, words)?)
}

fn validate_registered(
    layouts: &DrawLayouts,
    dual_source: DualSourceBlending,
    id: ProgramId,
    registered: &RegisteredProgram,
) -> Result<ValidatedProgram, VulkanDrawError> {
    let program = Program::parse_registered(id, registered.wgsl(), registered.input())?;
    let vertex_entry = program.vertex_entry();
    let vertex = program.words(ShaderStage::Vertex, vertex_entry)?;
    let fragments = (ProgramBrushing::of_input(registered.input()).iter())
        .map(|&brushing| {
            let entry_point = PipelineKey::Program(id, brushing).fragment_entry(dual_source);
            let fragment = program.words(ShaderStage::Fragment, entry_point)?;
            (layouts.of_program(id, brushing, dual_source))
                .require_shaders(&vertex, &fragment)
                .map_err(|source| VulkanDrawError::ProgramInterface {
                    program: ShaderProgram::Registered(id),
                    entry_point,
                    source,
                })?;
            Ok((entry_point, fragment))
        })
        .collect::<Result<_, VulkanDrawError>>()?;
    Ok(ValidatedProgram::new(
        ShaderProgram::Registered(id),
        vertex_entry,
        vertex,
        fragments,
    ))
}

impl Pipelines {
    pub(crate) fn new(
        cache: &Arc<PipelineCache>,
        programs: &ProgramLayer,
    ) -> Result<Self, VulkanDrawError> {
        let device = cache.device();
        let sets = SetLayouts::new(device)?;
        let draw_constants = vec![PushConstantRange {
            stages: ShaderStages::new(ShaderStage::ALL),
            offset: 0,
            size: constant_bytes::<DrawConstants>()?,
        }];
        let dual_source = DualSourceBlending::of(device);
        let layouts = PipelineLayouts::new(device, &sets, &draw_constants)?;
        let registered = (programs.programs())
            .map(|(id, registered)| {
                let validated = validate_registered(&layouts.draws, dual_source, id, registered)?;
                Ok((id, Arc::new(validated)))
            })
            .collect::<Result<_, VulkanDrawError>>()?;
        Ok(Self {
            cache: Arc::clone(cache),
            working: RenderPasses {
                loading: render_pass(device, WORKING_FORMAT, AttachmentLoad::Load)?,
                clearing: render_pass(device, WORKING_FORMAT, AttachmentLoad::Clear)?,
            },
            blur_pass: render_pass(device, BLUR_FORMAT, AttachmentLoad::DontCare)?,
            level_pass: render_pass(device, LEVEL_FORMAT, AttachmentLoad::DontCare)?,
            dual_source,
            layouts,
            sets,
            draw_constants,
            external: ExternalLayouts::default(),
            registered,
            modules: HashMap::new(),
            built: HashMap::new(),
        })
    }

    pub(crate) fn prepare(
        &mut self,
        keys: impl IntoIterator<Item = PipelineKey>,
    ) -> Result<(), DrawError> {
        for key in keys {
            if !self.built.contains_key(&key) {
                let pipeline = self.build(key)?;
                let _first_build = self.built.insert(key, pipeline);
            }
        }
        Ok(())
    }

    fn build(&mut self, key: PipelineKey) -> Result<Arc<GraphicsPipeline>, DrawError> {
        let Self {
            cache,
            sets,
            working,
            blur_pass,
            level_pass,
            dual_source,
            draw_constants,
            layouts,
            external,
            registered,
            modules,
            ..
        } = self;
        let encode_pass;
        let (pass, layout, blend) = match key {
            PipelineKey::Draw(brushing, route) => (
                &working.loading,
                layouts.draws.of(Shading::Built(brushing), route),
                route.blend(),
            ),
            PipelineKey::Program(program, brushing) => (
                &working.loading,
                layouts.draws.of_program(program, brushing, *dual_source),
                brushing.route(*dual_source).blend(),
            ),
            PipelineKey::External(route) => {
                let build = ExternalBuild {
                    device: cache.device(),
                    frame: &sets.frame,
                    constants: draw_constants,
                };
                let (_brushing, _sampling, blend_route) = route;
                let layout = external.pipeline_layout(&build, ExternalSet::of(route))?;
                (&working.loading, layout, blend_route.blend())
            }
            PipelineKey::Blur(_) => (&*blur_pass, &layouts.blur, None),
            PipelineKey::Encode(texels) => {
                let device = cache.device();
                encode_pass = render_pass(device, texels.format(), AttachmentLoad::Load)?;
                (&encode_pass, &layouts.encode, None)
            }
            PipelineKey::Decode => (&working.loading, &layouts.decode, None),
            PipelineKey::Copy => (&working.loading, &layouts.copy, None),
            PipelineKey::HalveLevel => (&*level_pass, &layouts.levels, None),
            PipelineKey::PlaceLevel => (&working.loading, &layouts.levels, None),
        };
        let program = key.program();
        let compiled = match modules.entry(program) {
            Entry::Occupied(compiled) => compiled.into_mut(),
            Entry::Vacant(missing) => missing.insert(modules_of(cache, program, registered)?),
        };
        let shape = PipelineShape {
            pass,
            layout,
            entry: key.fragment_entry(*dual_source),
            blend,
        };
        Ok(compiled.build(cache, shape)?)
    }

    pub(crate) fn pipeline(
        &self,
        key: PipelineKey,
    ) -> Result<&Arc<GraphicsPipeline>, VulkanDrawError> {
        (self.built.get(&key)).ok_or(VulkanDrawError::PipelineNotPrepared {
            program: key.program(),
            entry_point: key.fragment_entry(self.dual_source),
        })
    }

    pub(crate) fn run(
        &self,
        shading: Shading,
        route: BlendRoute,
    ) -> Result<&Arc<GraphicsPipeline>, VulkanDrawError> {
        self.pipeline(PipelineKey::of_run(shading, route))
    }

    pub(crate) const fn external(&self) -> &ExternalLayouts {
        &self.external
    }

    pub(crate) fn draws_program(&self, program: ProgramId) -> bool {
        self.registered.contains_key(&program)
    }
}

#[cfg(test)]
mod tests;
