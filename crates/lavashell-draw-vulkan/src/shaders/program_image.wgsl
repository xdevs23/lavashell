// SPDX-License-Identifier: GPL-3.0-only
var<private> program_pixel: vec2<i32>;
var<private> program_offset: vec2<f32>;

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

fn shade_program_with(fragment: Fragment, coverage: vec4<f32>) -> Shaded {
    let at = program_position(fragment);
    program_pixel = pixel_of(fragment);
    program_offset = fragment.offset;
    return Shaded(coverage, run_program(at));
}

fn shade_program(fragment: Fragment) -> Shaded {
    let coverage = vec4<f32>(coverage_of(instance_at(fragment.index), fragment));
    return shade_program_with(fragment, covered_or_discarded(coverage));
}

@fragment
fn fs_program_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_program(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_program_dual(fragment: Fragment) -> DualOutput {
    let shaded = shade_program(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_program_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_program(fragment);
    return read_output(shaded, pixel_of(fragment));
}

fn shade_masked_program(fragment: Fragment) -> Shaded {
    let instance = instance_at(fragment.index);
    let coverage = coverage_of(instance, fragment) * mask_coverage(instance, local_pixel(fragment));
    return shade_program_with(fragment, covered_or_discarded(coverage));
}

@fragment
fn fs_masked_program_single(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_masked_program(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_masked_program_dual(fragment: Fragment) -> DualOutput {
    let shaded = shade_masked_program(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_masked_program_read(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_masked_program(fragment);
    return read_output(shaded, pixel_of(fragment));
}
