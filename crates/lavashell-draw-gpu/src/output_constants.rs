// SPDX-License-Identifier: GPL-3.0-only
use crate::word_space::narrow_to_f32;
use lavashell_draw::{ColorPrimaries, DrawError, GamutMatrix, OutputColorSpace, OutputEncoding};
use lavashell_draw_shaders::records::{DecodeConstants, EncodeConstants};
use lavashell_draw_shaders::shader_codes::{OutputChannels, ShaderCode};

pub fn encode_constants(space: OutputColorSpace) -> Result<EncodeConstants, DrawError> {
    let (channels, code_steps) = match space.encoder_code_steps() {
        Some([color, .., alpha]) => (OutputChannels::Codes, [f32::from(color), f32::from(alpha)]),
        None => (OutputChannels::Floats, [0.0; 2]),
    };
    Ok(EncodeConstants {
        working_to_output: matrix_rows(OutputEncoding::new(space).working_to_output())?,
        code_steps,
        transfer: space.encoder_transfer().code(),
        channels: channels.code(),
    })
}

pub fn decode_constants(
    space: OutputColorSpace,
    clear: [f32; 4],
) -> Result<DecodeConstants, DrawError> {
    let output_to_working = space.primaries().to_primaries(ColorPrimaries::Rec2020);
    Ok(DecodeConstants {
        clear,
        output_to_working: matrix_rows(output_to_working)?,
        transfer: space.encoder_transfer().code(),
        alignment_padding: [0; 3],
    })
}

fn matrix_rows(matrix: GamutMatrix) -> Result<[[f32; 4]; 3], DrawError> {
    let [red, green, blue] = matrix.rows();
    let row = |[a, b, c]: [f64; 3]| narrow_to_f32([a, b, c, 0.0]);
    Ok([row(red)?, row(green)?, row(blue)?])
}
