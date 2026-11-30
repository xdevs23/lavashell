// SPDX-License-Identifier: GPL-3.0-only
fn run_program(local: vec2<f32>) -> vec4<f32> {
    let optics = Optics(program_parameter(0), program_parameter(1), program_parameter(2));
    let shape = parameter_box(3u);
    return refracted(optics, box_lens(shape, local), box_exact(shape, local).distance, local);
}
