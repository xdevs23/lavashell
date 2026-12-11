// SPDX-License-Identifier: GPL-3.0-only
struct ProgramCall {
    local_x: vec4<f32>,
    local_y: vec4<f32>,
    data: vec4<u32>,
};

var<private> program_call: ProgramCall;

fn program_float(first_word: u32, index: u32) -> f32 {
    let at = first_word * 4u + index;
    return bitcast<f32>(frame_word(at / 4u)[at % 4u]);
}

fn program_parameter(index: u32) -> f32 {
    return program_float(program_call.data.x, index);
}

fn program_element(index: u32) -> f32 {
    return program_float(program_call.data.y, index);
}

fn program_element_floats() -> u32 {
    return program_call.data.z;
}

fn program_position(fragment: IndexedFragment) -> vec2<f32> {
    let call = fragment.paint_index.x;
    program_call = ProgramCall(frame_floats_at(call), frame_floats_at(call + 1u), frame_word(call + 2u));
    return paint_position(
        fragment.paint_index.y,
        local_position(fragment.position, fragment.offset_opacity_clip.xy),
    );
}
