// SPDX-License-Identifier: GPL-3.0-only
fn element_box(element: u32) -> FieldBox {
    let first = element * BOX_FLOATS;
    return FieldBox(
        vec2<f32>(program_element(first), program_element(first + 1u)),
        vec2<f32>(program_element(first + 2u), program_element(first + 3u)),
        vec4<f32>(
            program_element(first + 4u),
            program_element(first + 5u),
            program_element(first + 6u),
            program_element(first + 7u),
        ),
    );
}

fn run_program(local: vec2<f32>) -> vec4<f32> {
    let optics = Optics(program_parameter(0), program_parameter(1), program_parameter(2));
    let blend = program_parameter(3);
    let extent = FieldBox(
        vec2<f32>(program_parameter(4), program_parameter(5)),
        vec2<f32>(program_parameter(6), program_parameter(7)),
        vec4<f32>(0.0),
    );
    let first = parameter_box(8u);
    var lens = box_lens(first, local);
    var exact = box_exact(first, local);
    let members = program_element_floats() / BOX_FLOATS;
    for (var element = 0u; element < members; element++) {
        let member = element_box(element);
        lens = lens_smooth_union(lens, box_lens(member, local), blend);
        exact = exact_smooth_union(exact, box_exact(member, local), blend);
    }
    lens = lens_limited_by(lens, box_lens(extent, local));
    exact = exact_farther(exact, box_exact(extent, local));
    return refracted(optics, lens, exact.distance, local);
}
