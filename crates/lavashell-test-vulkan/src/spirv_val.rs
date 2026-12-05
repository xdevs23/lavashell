// SPDX-License-Identifier: GPL-3.0-only
use lavashell_test_ash::{SpirvValError, validate_spirv_words};
use lavashell_vulkan::ValidatedShaderWords;

pub fn validate_with_spirv_val(shader: &ValidatedShaderWords) -> Result<(), SpirvValError> {
    validate_spirv_words(shader.words())
}
