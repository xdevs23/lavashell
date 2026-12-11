// SPDX-License-Identifier: GPL-3.0-only
use crate::error::VulkanDrawError;
use lavashell_draw_shaders::Program;
use lavashell_vulkan::{
    Device, ImageSamplerPair, ShaderModule, ShaderPrecision, ShaderStage, ValidatedShaderWords,
};
use std::sync::Arc;

const fn failed(
    program: &Program,
    entry_point: &'static str,
) -> impl Fn(lavashell_vulkan::Error) -> VulkanDrawError {
    VulkanDrawError::compile(program.id(), entry_point)
}

pub(crate) fn words(
    program: &Program,
    stage: ShaderStage,
    entry_point: &'static str,
) -> Result<ValidatedShaderWords, VulkanDrawError> {
    ValidatedShaderWords::compile(program.module(), stage, entry_point)
        .map_err(|error| failed(program, entry_point)(error.into()))
}

pub(crate) fn stage_module(
    device: &Arc<Device>,
    program: &Program,
    stage: ShaderStage,
    entry_point: &'static str,
) -> Result<ShaderModule, VulkanDrawError> {
    let words = words(program, stage, entry_point)?;
    ShaderModule::new(device, &words).map_err(failed(program, entry_point))
}

pub(crate) fn fragment_words(
    program: &Program,
    entry_point: &'static str,
    precision: ShaderPrecision,
) -> Result<ValidatedShaderWords, VulkanDrawError> {
    words(program, ShaderStage::Fragment, entry_point)?
        .with_precision(precision)
        .map_err(|error| failed(program, entry_point)(error.into()))
}

pub(crate) fn fragment_module(
    device: &Arc<Device>,
    program: &Program,
    entry_point: &'static str,
    precision: ShaderPrecision,
) -> Result<ShaderModule, VulkanDrawError> {
    let words = fragment_words(program, entry_point, precision)?;
    ShaderModule::new(device, &words).map_err(failed(program, entry_point))
}

pub(crate) fn combined_words(
    program: &Program,
    entry_point: &'static str,
    pair: ImageSamplerPair,
) -> Result<ValidatedShaderWords, VulkanDrawError> {
    (words(program, ShaderStage::Fragment, entry_point)?)
        .combine_image_sampler(pair)
        .map_err(|error| failed(program, entry_point)(error.into()))
}

pub(crate) fn combining_fragment_module(
    device: &Arc<Device>,
    program: &Program,
    entry_point: &'static str,
    pair: ImageSamplerPair,
    precision: ShaderPrecision,
) -> Result<ShaderModule, VulkanDrawError> {
    let words = combined_words(program, entry_point, pair)?
        .with_precision(precision)
        .map_err(|error| failed(program, entry_point)(error.into()))?;
    ShaderModule::new(device, &words).map_err(failed(program, entry_point))
}

#[cfg(test)]
mod tests;
