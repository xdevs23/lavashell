// SPDX-License-Identifier: GPL-3.0-only
struct ProgramCall {
    local_x: vec4<f32>,
    local_y: vec4<f32>,
    data: vec4<u32>,
};

var<private> program_call: ProgramCall;
var<private> program_pixel: vec2<i32>;
var<private> program_offset: vec2<f32>;

fn program_float(first_word: u32, index: u32) -> f32 {
    let at = first_word * 4u + index;
    return bitcast<f32>(paint_words[at / 4u][at % 4u]);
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

fn program_input() -> vec4<f32> {
    return layer_texel(program_pixel);
}

fn program_input_at(at: vec2<f32>) -> vec4<f32> {
    let point = vec3<f32>(at, 1.0);
    let local = vec2<f32>(dot(program_call.local_x.xyz, point), dot(program_call.local_y.xyz, point));
    let device = local + program_offset;
    let last = constants.viewport - vec2<f32>(1.0);
    let centred = clamp(device - vec2<f32>(0.5), vec2<f32>(0.0), last);
    let low = floor(centred);
    let fraction = centred - low;
    let near = vec2<i32>(low);
    let far = vec2<i32>(min(low + vec2<f32>(1.0), last));
    let top = mix(layer_texel(near), layer_texel(vec2<i32>(far.x, near.y)), fraction.x);
    let bottom = mix(layer_texel(vec2<i32>(near.x, far.y)), layer_texel(far), fraction.x);
    return mix(top, bottom, fraction.y);
}

fn shade_program(fragment: Fragment) -> Shaded {
    let instance = instances[fragment.index];
    let point = vec3<f32>(local_position(fragment), 1.0);
    let at = vec2<f32>(dot(instance.paint_x.xyz, point), dot(instance.paint_y.xyz, point));
    let call = instance.paint.y;
    program_call = ProgramCall(paint_at(call), paint_at(call + 1u), paint_words[call + 2u]);
    program_pixel = pixel_of(fragment);
    program_offset = fragment.offset;
    return Shaded(vec4<f32>(coverage_of(instance, fragment)), run_program(at));
}

@fragment
fn fs_program_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_program(fragment));
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_program_dual(fragment: Fragment) -> DualOutput {
    let shaded = uncovered_discarded(shade_program(fragment));
    return dual_output(shaded);
}

@fragment
fn fs_program_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_program(fragment));
    return read_output(shaded, pixel_of(fragment));
}

fn shade_masked_program(fragment: Fragment) -> Shaded {
    let shaded = shade_program(fragment);
    let mask = mask_coverage(instances[fragment.index], local_pixel(fragment));
    return Shaded(shaded.coverage * mask, shaded.source);
}

@fragment
fn fs_masked_program_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_masked_program(fragment));
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_masked_program_dual(fragment: Fragment) -> DualOutput {
    let shaded = uncovered_discarded(shade_masked_program(fragment));
    return dual_output(shaded);
}

@fragment
fn fs_masked_program_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_masked_program(fragment));
    return read_output(shaded, pixel_of(fragment));
}
