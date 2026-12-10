// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_state::{dual_source_of, pipeline_blend};
use crate::error::{BackendStep, VulkanDrawError};
use crate::external_layouts::{EXTERNAL_PAIR, ExternalBuild, ExternalLayouts, ExternalRoute};
use crate::output_encode::OutputTexels;
use crate::program_modules::{PipelineShape, ProgramModules, ProgramWords, ValidatedProgram};
use crate::spirv_programs::words;
use crate::steps::Shading;
use crate::texture_slots::texture_layout_bindings;
use lavashell_draw::{DrawError, ProgramId, ProgramLayer, RegisteredProgram};
use lavashell_draw_gpu::{CountedValue, ProgramSupport};
use lavashell_draw_shaders::records::{
    BlurConstants, DecodeConstants, DrawConstants, EncodeConstants, LevelConstants,
};
use lavashell_draw_shaders::{
    BlendRoute, BlurStep, Brushing, COPY_ENTRY, DECODE_ENTRY, DualSource, ENCODE_ENTRY,
    FRAME_GROUP, HALVE_LEVEL_ENTRY, PLACE_LEVEL_ENTRY, Program, ProgramBrushing, ShaderGroup,
    ShaderProgram, ShaderResource, ShaderTarget, TEXTURE_GROUP,
};
use lavashell_enum_values::FlagSet;
use lavashell_vulkan::{
    AttachmentLayout, AttachmentLoad, ColorAttachment, ColorFormat, DescriptorBinding,
    DescriptorKind, DescriptorSetLayout, Device, GraphicsPipeline, PipelineCache, PipelineLayout,
    PushConstantRange, RenderPass, Sampler, ShaderStage, ShaderStages,
};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const WORKING_FORMAT: ColorFormat = ColorFormat::R16G16B16A16Sfloat;
pub(crate) const BLUR_FORMAT: ColorFormat = ColorFormat::R16G16B16A16Sfloat;
pub(crate) const LEVEL_FORMAT: ColorFormat = ColorFormat::R32G32B32A32Sfloat;

pub(crate) const SINGLE_IMAGE_BINDING: u32 = ShaderResource::SourceImage.binding().binding;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PipelineKey {
    Draw(Brushing, BlendRoute, ShaderGroup),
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
    pub(crate) textures: Arc<DescriptorSetLayout>,
    pub(crate) single_image: Arc<DescriptorSetLayout>,
    pub(crate) blur: Arc<DescriptorSetLayout>,
}

pub(crate) struct RenderPasses {
    pub(crate) loading: Arc<RenderPass>,
    pub(crate) clearing: Arc<RenderPass>,
    pub(crate) discarding: Arc<RenderPass>,
}

struct DrawLayouts {
    untextured: Arc<PipelineLayout>,
    textured: Arc<PipelineLayout>,
}

struct PipelineLayouts {
    draws: DrawLayouts,
    blur: Arc<PipelineLayout>,
    encode: Arc<PipelineLayout>,
    decode: Arc<PipelineLayout>,
    copy: Arc<PipelineLayout>,
    levels: Arc<PipelineLayout>,
}

pub(crate) struct PipelineShapes {
    pub(crate) sets: SetLayouts,
    pub(crate) working: RenderPasses,
    pub(crate) blur_pass: Arc<RenderPass>,
    pub(crate) linear_sampler: Arc<Sampler>,
    pub(crate) level_pass: Arc<RenderPass>,
    pub(crate) dual_source: DualSource,
    draw_constants: Vec<PushConstantRange>,
    layouts: PipelineLayouts,
}

pub(crate) struct Pipelines {
    cache: Arc<PipelineCache>,
    shapes: Arc<PipelineShapes>,
    external: ExternalLayouts,
    registered: HashMap<ProgramId, Arc<ValidatedProgram>>,
    modules: HashMap<ShaderProgram, ProgramModules>,
    building: Duration,
    built: HashMap<PipelineKey, Arc<GraphicsPipeline>>,
}

impl PipelineKey {
    pub(crate) const fn of_run(shading: Shading, route: BlendRoute) -> Self {
        match shading {
            Shading::Built(brushing, group) => Self::Draw(brushing, route, group),
            Shading::Program(program, brushing) => Self::Program(program, brushing),
            Shading::External(brushing, sampling) => Self::External((brushing, sampling, route)),
        }
    }

    const fn program(self) -> ShaderProgram {
        match self {
            Self::Draw(_, _, group) => ShaderProgram::Draw(group),
            Self::Program(program, _) => ShaderProgram::Registered(program),
            Self::External(_) => ShaderProgram::External,
            Self::Blur(_) => ShaderProgram::Blur,
            Self::Encode(_) => ShaderProgram::Encode,
            Self::Decode => ShaderProgram::Decode,
            Self::Copy => ShaderProgram::Copy,
            Self::HalveLevel | Self::PlaceLevel => ShaderProgram::Levels,
        }
    }

    fn fragment_entry(self, dual_source: DualSource) -> &'static str {
        match self {
            Self::Draw(brushing, route, _) => brushing.fragment_entry(route),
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
            frame: layout(&[
                storage(ShaderResource::FrameWords.binding().binding),
                storage(ShaderResource::InstanceOrder.binding().binding),
            ])
            .map_err(&create)?,
            textures: layout(&texture_layout_bindings()).map_err(&create)?,
            single_image: layout(&[sampled(SINGLE_IMAGE_BINDING)]).map_err(&create)?,
            blur: layout(&[
                sampled(SINGLE_IMAGE_BINDING),
                binding(
                    ShaderResource::SourceWords.binding().binding,
                    DescriptorKind::StorageBuffer,
                    fragment,
                ),
                binding(
                    ShaderResource::SourceSampler.binding().binding,
                    DescriptorKind::Sampler,
                    fragment,
                ),
            ])
            .map_err(&create)?,
        })
    }
}

pub(crate) fn render_pass(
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

pub(crate) fn placed_set_layouts(
    placed: &[(u32, &Arc<DescriptorSetLayout>)],
) -> Vec<Arc<DescriptorSetLayout>> {
    let mut ordered: Vec<_> = placed.to_vec();
    ordered.sort_by_key(|(group, _)| *group);
    ordered
        .into_iter()
        .map(|(_, layout)| Arc::clone(layout))
        .collect()
}

impl DrawLayouts {
    fn new(
        device: &Arc<Device>,
        sets: &SetLayouts,
        constants: &[PushConstantRange],
    ) -> Result<Self, VulkanDrawError> {
        let untextured = PipelineLayout::new(
            device,
            placed_set_layouts(&[(FRAME_GROUP, &sets.frame)]),
            constants.to_vec(),
        )
        .map_err(VulkanDrawError::at(BackendStep::CreatePipelines))?;
        let textured = PipelineLayout::new(
            device,
            placed_set_layouts(&[(FRAME_GROUP, &sets.frame), (TEXTURE_GROUP, &sets.textures)]),
            constants.to_vec(),
        )
        .map_err(VulkanDrawError::at(BackendStep::CreatePipelines))?;
        Ok(Self {
            untextured,
            textured,
        })
    }

    fn of(&self, shading: Shading, route: BlendRoute) -> &Arc<PipelineLayout> {
        if shading.samples_textures(route) {
            &self.textured
        } else {
            &self.untextured
        }
    }

    fn of_program(
        &self,
        program: ProgramId,
        brushing: ProgramBrushing,
        dual_source: DualSource,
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
        let single_image = &sets.single_image;
        Ok(Self {
            draws: DrawLayouts::new(device, sets, draw_constants)?,
            blur: fragment_layout::<BlurConstants>(device, &sets.blur)?,
            encode: fragment_layout::<EncodeConstants>(device, single_image)?,
            decode: fragment_layout::<DecodeConstants>(device, single_image)?,
            copy: PipelineLayout::new(device, vec![Arc::clone(single_image)], Vec::new())
                .map_err(VulkanDrawError::at(BackendStep::CreatePipelines))?,
            levels: fragment_layout::<LevelConstants>(device, single_image)?,
        })
    }
}

fn words_of(
    program: ShaderProgram,
    registered: &HashMap<ProgramId, Arc<ValidatedProgram>>,
) -> Result<ProgramWords, DrawError> {
    let target = ShaderTarget::VULKAN;
    let parsed = |program: Result<Program, _>| program.map_err(VulkanDrawError::Shaders);
    Ok(match program {
        ShaderProgram::Draw(group) => {
            ProgramWords::Separate(parsed(Program::parse_draw(group, target))?)
        }
        ShaderProgram::Blur => ProgramWords::Separate(parsed(Program::parse_blur(target))?),
        ShaderProgram::Encode => ProgramWords::Separate(parsed(Program::parse_encode(target))?),
        ShaderProgram::Decode => ProgramWords::Separate(parsed(Program::parse_decode(target))?),
        ShaderProgram::Copy => ProgramWords::Separate(parsed(Program::parse_copy(target))?),
        ShaderProgram::Levels => ProgramWords::Separate(parsed(Program::parse_levels(target))?),
        ShaderProgram::External => {
            ProgramWords::Combining(parsed(Program::parse_external(target))?, EXTERNAL_PAIR)
        }
        ShaderProgram::Registered(id) => ProgramWords::Validated(Arc::clone(
            (registered.get(&id)).ok_or(DrawError::UnregisteredProgram { program: id })?,
        )),
    })
}

fn compiled(
    modules: &mut HashMap<ShaderProgram, ProgramModules>,
    program: ShaderProgram,
    compile: impl FnOnce() -> Result<ProgramModules, DrawError>,
) -> Result<&mut ProgramModules, DrawError> {
    Ok(match modules.entry(program) {
        Entry::Occupied(compiled) => compiled.into_mut(),
        Entry::Vacant(missing) => missing.insert(compile()?),
    })
}

fn validate_registered(
    layouts: &DrawLayouts,
    dual_source: DualSource,
    id: ProgramId,
    registered: &RegisteredProgram,
) -> Result<ValidatedProgram, VulkanDrawError> {
    let program = Program::parse_registered(
        id,
        registered.wgsl(),
        registered.input(),
        ShaderTarget::VULKAN,
    )?;
    let vertex_entry = program.vertex_entry();
    let vertex = words(&program, ShaderStage::Vertex, vertex_entry)?;
    let fragments = (ProgramBrushing::of_input(registered.input()).iter())
        .map(|&brushing| {
            let entry_point = PipelineKey::Program(id, brushing).fragment_entry(dual_source);
            let fragment = words(&program, ShaderStage::Fragment, entry_point)?;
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

impl PipelineShapes {
    pub(crate) fn new(device: &Arc<Device>) -> Result<Self, VulkanDrawError> {
        let sets = SetLayouts::new(device)?;
        let draw_constants = vec![PushConstantRange {
            stages: ShaderStages::new(ShaderStage::ALL),
            offset: 0,
            size: constant_bytes::<DrawConstants>()?,
        }];
        let linear_sampler = Sampler::linear_clamp(device)
            .map_err(VulkanDrawError::at(BackendStep::CreatePipelines))?;
        Ok(Self {
            working: RenderPasses {
                loading: render_pass(device, WORKING_FORMAT, AttachmentLoad::Load)?,
                clearing: render_pass(device, WORKING_FORMAT, AttachmentLoad::Clear)?,
                discarding: render_pass(device, WORKING_FORMAT, AttachmentLoad::DontCare)?,
            },
            blur_pass: render_pass(device, BLUR_FORMAT, AttachmentLoad::DontCare)?,
            linear_sampler,
            level_pass: render_pass(device, LEVEL_FORMAT, AttachmentLoad::DontCare)?,
            dual_source: dual_source_of(device),
            layouts: PipelineLayouts::new(device, &sets, &draw_constants)?,
            sets,
            draw_constants,
        })
    }
}

impl Pipelines {
    pub(crate) fn new(
        cache: &Arc<PipelineCache>,
        programs: &ProgramLayer,
    ) -> Result<Self, VulkanDrawError> {
        let shapes = PipelineShapes::new(cache.device())?;
        let registered = (programs.programs())
            .map(|(id, registered)| {
                let draws = &shapes.layouts.draws;
                let validated = validate_registered(draws, shapes.dual_source, id, registered)?;
                Ok((id, Arc::new(validated)))
            })
            .collect::<Result<_, VulkanDrawError>>()?;
        Ok(Self::with_shapes(cache, Arc::new(shapes), registered))
    }

    pub(crate) fn sharing_shapes(&self, cache: &Arc<PipelineCache>) -> Self {
        Self::with_shapes(cache, Arc::clone(&self.shapes), HashMap::new())
    }

    pub(crate) const fn cache(&self) -> &Arc<PipelineCache> {
        &self.cache
    }

    fn with_shapes(
        cache: &Arc<PipelineCache>,
        shapes: Arc<PipelineShapes>,
        registered: HashMap<ProgramId, Arc<ValidatedProgram>>,
    ) -> Self {
        Self {
            cache: Arc::clone(cache),
            shapes,
            external: ExternalLayouts::default(),
            registered,
            modules: HashMap::new(),
            built: HashMap::new(),
            building: Duration::ZERO,
        }
    }

    pub(crate) fn device(&self) -> &Arc<Device> {
        self.cache.device()
    }

    pub(crate) const fn shapes(&self) -> &Arc<PipelineShapes> {
        &self.shapes
    }

    pub(crate) fn prepare(
        &mut self,
        keys: impl IntoIterator<Item = PipelineKey>,
    ) -> Result<(), DrawError> {
        for key in keys {
            if !self.built.contains_key(&key) {
                let started = Instant::now();
                let pipeline = self.build(key)?;
                self.building += started.elapsed();
                let _first_build = self.built.insert(key, pipeline);
            }
        }
        Ok(())
    }

    pub(crate) fn built(
        &self,
        keys: impl IntoIterator<Item = PipelineKey>,
    ) -> Vec<(PipelineKey, Arc<GraphicsPipeline>)> {
        (keys.into_iter())
            .filter_map(|key| Some((key, Arc::clone(self.built.get(&key)?))))
            .collect()
    }

    pub(crate) const fn time_spent_building(&self) -> Duration {
        self.building
    }

    pub(crate) fn is_built(&self, key: PipelineKey) -> bool {
        self.built.contains_key(&key)
    }

    pub(crate) fn adopt(&mut self, prebuilt: Vec<(PipelineKey, Arc<GraphicsPipeline>)>) {
        for (key, pipeline) in prebuilt {
            let _built_here_meanwhile = self.built.entry(key).or_insert(pipeline);
        }
    }

    fn modules(&mut self, program: ShaderProgram) -> Result<&mut ProgramModules, DrawError> {
        let Self {
            cache,
            registered,
            modules,
            ..
        } = self;
        compiled(modules, program, || {
            Ok(ProgramModules::new(cache, words_of(program, registered)?)?)
        })
    }

    fn build(&mut self, key: PipelineKey) -> Result<Arc<GraphicsPipeline>, DrawError> {
        let shapes = Arc::clone(&self.shapes);
        let PipelineShapes {
            sets,
            working,
            blur_pass,
            level_pass,
            dual_source,
            draw_constants,
            layouts,
            ..
        } = &*shapes;
        let encode_pass;
        let (pass, layout, blend) = match key {
            PipelineKey::Draw(brushing, route, group) => (
                &working.loading,
                layouts.draws.of(Shading::Built(brushing, group), route),
                pipeline_blend(route),
            ),
            PipelineKey::Program(program, brushing) => (
                &working.loading,
                layouts.draws.of_program(program, brushing, *dual_source),
                pipeline_blend(brushing.route(*dual_source)),
            ),
            PipelineKey::External((_brushing, sampling, route)) => {
                let build = ExternalBuild {
                    device: self.cache.device(),
                    frame: &sets.frame,
                    constants: draw_constants,
                };
                let layout = self.external.pipeline_layout(&build, sampling)?;
                (&working.loading, layout, pipeline_blend(route))
            }
            PipelineKey::Blur(_) => (blur_pass, &layouts.blur, None),
            PipelineKey::Encode(texels) => {
                let device = self.cache.device();
                encode_pass = render_pass(device, texels.format(), AttachmentLoad::Load)?;
                (&encode_pass, &layouts.encode, None)
            }
            PipelineKey::Decode => (&working.loading, &layouts.decode, None),
            PipelineKey::Copy => (&working.loading, &layouts.copy, None),
            PipelineKey::HalveLevel => (level_pass, &layouts.levels, None),
            PipelineKey::PlaceLevel => (&working.loading, &layouts.levels, None),
        };
        let layout = Arc::clone(layout);
        let shape = PipelineShape {
            pass,
            layout: &layout,
            entry: key.fragment_entry(*dual_source),
            blend,
        };
        let cache = Arc::clone(&self.cache);
        Ok(self.modules(key.program())?.build(&cache, shape)?)
    }

    pub(crate) fn pipeline(
        &self,
        key: PipelineKey,
    ) -> Result<&Arc<GraphicsPipeline>, VulkanDrawError> {
        (self.built.get(&key)).ok_or(VulkanDrawError::PipelineNotPrepared {
            program: key.program(),
            entry_point: key.fragment_entry(self.shapes.dual_source),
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
}

impl ProgramSupport for Pipelines {
    fn draws_program(&self, program: ProgramId) -> bool {
        self.registered.contains_key(&program)
    }
}

#[cfg(test)]
mod tests;
