// SPDX-License-Identifier: GPL-3.0-only
const SEGMENT_FLOATS: u32 = 4u;
const FARTHEST_DISTANCE: f32 = 3.4e38;

fn element_segment(element: u32) -> vec4<f32> {
    let first = element * SEGMENT_FLOATS;
    return vec4<f32>(
        program_element(first),
        program_element(first + 1u),
        program_element(first + 2u),
        program_element(first + 3u),
    );
}

fn nearest_on_segment(point: vec2<f32>, segment: vec4<f32>) -> vec2<f32> {
    let edge = segment.zw - segment.xy;
    let squared = dot(edge, edge);
    var along = 0.0;
    if squared > 0.0 {
        along = clamp(dot(point - segment.xy, edge) / squared, 0.0, 1.0);
    }
    return segment.xy + edge * along;
}

fn crosses_ray_to_the_right(point: vec2<f32>, segment: vec4<f32>) -> bool {
    return (segment.y > point.y) != (segment.w > point.y)
        && point.x < segment.x + (point.y - segment.y) * (segment.z - segment.x) / (segment.w - segment.y);
}

fn outline_exact_distance(point: vec2<f32>) -> f32 {
    let segments = program_element_floats() / SEGMENT_FLOATS;
    var nearest = FARTHEST_DISTANCE;
    var inside = false;
    for (var element = 0u; element < segments; element++) {
        let segment = element_segment(element);
        nearest = min(nearest, length(point - nearest_on_segment(point, segment)));
        if crosses_ray_to_the_right(point, segment) {
            inside = !inside;
        }
    }
    return select(nearest, -nearest, inside);
}

fn outline_lens(point: vec2<f32>, radius: f32, exact: f32) -> LensField {
    let smoothing = lens_length(radius);
    let segments = program_element_floats() / SEGMENT_FLOATS;
    var sum = vec4<f32>(0.0);
    for (var element = 0u; element < segments; element++) {
        let segment = element_segment(element);
        let edge = segment.zw - segment.xy;
        let edge_length = length(edge);
        if edge_length > 0.0 {
            let outward = vec2<f32>(edge.y, -edge.x) / edge_length;
            let distance = length(point - nearest_on_segment(point, segment));
            let near = max(1.0 - (distance - abs(exact)) / smoothing, 0.0);
            let line = dot(point - segment.xy, outward);
            sum += vec4<f32>(outward, min(line, exact) - exact, 1.0) * near * near;
        }
    }
    if sum.w > 0.0 {
        return LensField(sum.xy / sum.w, sum.z / sum.w + exact, smoothing);
    }
    return LensField(vec2<f32>(0.0), exact, smoothing);
}

fn run_program(local: vec2<f32>) -> vec4<f32> {
    let optics = Optics(program_parameter(0), program_parameter(1), program_parameter(2));
    let exact = outline_exact_distance(local);
    return refracted(optics, outline_lens(local, program_parameter(3), exact), exact, local);
}
