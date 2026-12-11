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

fn shade_program_with(fragment: IndexedFragment, coverage: vec4<f32>) -> Shaded {
    let at = program_position(fragment);
    program_pixel = pixel_of(fragment.position);
    program_offset = fragment.offset_opacity_clip.xy;
    return Shaded(coverage, run_program(at));
}

fn shade_program(fragment: IndexedFragment) -> Shaded {
    let coverage = vec4<f32>(indexed_coverage(fragment));
    return shade_program_with(fragment, covered_or_discarded(coverage));
}

@fragment
fn fs_program_single(fragment: IndexedFragment) -> @location(0) vec4<f32> {
    let shaded = shade_program(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_program_dual(fragment: IndexedFragment) -> DualOutput {
    let shaded = shade_program(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_program_read(fragment: IndexedFragment) -> @location(0) vec4<f32> {
    let shaded = shade_program(fragment);
    return read_output(shaded, pixel_of(fragment.position));
}

fn shade_masked_program(fragment: IndexedFragment) -> Shaded {
    let coverage = masked_coverage(
        indexed_coverage(fragment),
        fragment.shape,
        local_position(fragment.position, fragment.offset_opacity_clip.xy),
    );
    return shade_program_with(fragment, coverage);
}

@fragment
fn fs_masked_program_single(fragment: IndexedFragment) -> @location(0) vec4<f32> {
    let shaded = shade_masked_program(fragment);
    return shaded.source * shaded.coverage;
}

@fragment
fn fs_masked_program_dual(fragment: IndexedFragment) -> DualOutput {
    let shaded = shade_masked_program(fragment);
    return dual_output(shaded);
}

@fragment
fn fs_masked_program_read(fragment: IndexedFragment) -> @location(0) vec4<f32> {
    let shaded = shade_masked_program(fragment);
    return read_output(shaded, pixel_of(fragment.position));
}
