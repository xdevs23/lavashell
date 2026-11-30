// SPDX-License-Identifier: GPL-3.0-only
fn element_box(element: u32) -> FieldBox {
    var values: array<f32, 8>;
    for (var index = 0u; index < BOX_FLOATS; index++) {
        values[index] = program_element(element * BOX_FLOATS + index);
    }
    return field_box_at(values);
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
