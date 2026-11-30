// SPDX-License-Identifier: GPL-3.0-only
use crate::ValidatedShaderWords;
use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Debug, thiserror::Error)]
pub enum SpirvValError {
    #[error("cannot run spirv-val")]
    Run(#[source] std::io::Error),
    #[error("spirv-val refuses the words for Vulkan 1.1: {diagnostics}")]
    Refused { diagnostics: String },
}

pub fn validate_with_spirv_val(shader: &ValidatedShaderWords) -> Result<(), SpirvValError> {
    let mut validator = Command::new("spirv-val")
        .args(["--target-env", "vulkan1.1", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(SpirvValError::Run)?;
    let bytes: Vec<u8> = (shader.words().iter())
        .flat_map(|word| word.to_le_bytes())
        .collect();
    if let Some(mut input) = validator.stdin.take() {
        input.write_all(&bytes).map_err(SpirvValError::Run)?;
    }
    let verdict = validator.wait_with_output().map_err(SpirvValError::Run)?;
    if verdict.status.success() {
        Ok(())
    } else {
        Err(SpirvValError::Refused {
            diagnostics: String::from_utf8_lossy(&verdict.stderr).into_owned(),
        })
    }
}
