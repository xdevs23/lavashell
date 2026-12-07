// SPDX-License-Identifier: GPL-3.0-only
const LENS_LENGTH_PER_RADIUS: f32 = 0.6;
const SHORTEST_LENS_LENGTH: f32 = 10.0;
const BOX_INTERSECTION_BLEND_RADIUS: f32 = 6.0;
const BOX_FLOATS: u32 = 8u;

struct LensField {
    gradient: vec2<f32>,
    distance: f32,
    length: f32,
};

fn parameter_box(first: u32) -> FieldBox {
    return FieldBox(
        vec2<f32>(program_parameter(first), program_parameter(first + 1u)),
        vec2<f32>(program_parameter(first + 2u), program_parameter(first + 3u)),
        vec4<f32>(
            program_parameter(first + 4u),
            program_parameter(first + 5u),
            program_parameter(first + 6u),
            program_parameter(first + 7u),
        ),
    );
}

fn lens_length(radius: f32) -> f32 {
    return max(radius * LENS_LENGTH_PER_RADIUS, SHORTEST_LENS_LENGTH);
}

fn blended_radius(local: vec2<f32>, radii: vec4<f32>) -> f32 {
    let band = lens_length(max(max(radii.x, radii.y), max(radii.z, radii.w)));
    let right = smoothstep(-band, band, local.x);
    let below = smoothstep(-band, band, local.y);
    let top = mix(radii.x, radii.y, right);
    let bottom = mix(radii.w, radii.z, right);
    return mix(top, bottom, below);
}

fn box_lens(shape: FieldBox, point: vec2<f32>) -> LensField {
    let half = shape.size * 0.5;
    let local = point - shape.origin - half;
    let radius = blended_radius(local, shape.radii);
    let smoothing = lens_length(radius);
    let center = max(vec2<f32>(smoothing) - abs(local), vec2<f32>(0.0));
    let q = abs(local) + center * center / (2.0 * smoothing) - (half - radius);
    let local_gradient = sign(local) * (1.0 - center / smoothing);
    let positive_weight = clamp(0.5 + 0.5 * q / smoothing, vec2<f32>(0.0), vec2<f32>(1.0));
    let outside = q * positive_weight + smoothing * positive_weight * (1.0 - positive_weight);
    let outside_length = length(outside);
    let edge_weight = clamp(0.5 + 0.5 * (q.x - q.y) / smoothing, 0.0, 1.0);
    let nearest = mix(q.y, q.x, edge_weight) + smoothing * edge_weight * (1.0 - edge_weight);
    let inside_weight = clamp(0.5 - 0.5 * nearest / smoothing, 0.0, 1.0);
    let inside = nearest * inside_weight - smoothing * inside_weight * (1.0 - inside_weight);
    var outside_gradient = vec2<f32>(0.0);
    if outside_length > 0.0 {
        outside_gradient = outside * positive_weight / outside_length;
    }
    let gradient = outside_gradient + inside_weight * vec2<f32>(edge_weight, 1.0 - edge_weight);
    return LensField(gradient * local_gradient, outside_length + inside - radius, smoothing);
}

fn exact_smooth_intersection(a: ExactField, b: ExactField, blend: f32) -> ExactField {
    let negated = exact_smooth_union(
        ExactField(-a.gradient, -a.distance),
        ExactField(-b.gradient, -b.distance),
        blend,
    );
    return ExactField(-negated.gradient, -negated.distance);
}

fn lens_smooth_union(a: LensField, b: LensField, given_blend: f32) -> LensField {
    let blend = max(given_blend, max(a.length, b.length));
    var near = b;
    var far = a;
    if a.distance < b.distance {
        near = a;
        far = b;
    }
    let share = smooth_share(a.distance, b.distance, blend) * 0.5;
    return LensField(
        mix(near.gradient, far.gradient, share),
        smooth_min(a.distance, b.distance, blend),
        mix(near.length, far.length, share),
    );
}

fn lens_limited_by(field: LensField, bounds: LensField) -> LensField {
    let limited = exact_smooth_intersection(
        ExactField(field.gradient, field.distance),
        ExactField(bounds.gradient, bounds.distance),
        BOX_INTERSECTION_BLEND_RADIUS,
    );
    return LensField(limited.gradient, limited.distance, field.length);
}
