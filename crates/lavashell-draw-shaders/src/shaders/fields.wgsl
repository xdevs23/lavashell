// SPDX-License-Identifier: GPL-3.0-only
struct FieldBox {
    origin: vec2<f32>,
    size: vec2<f32>,
    radii: vec4<f32>,
};

struct ExactField {
    gradient: vec2<f32>,
    distance: f32,
};

fn smooth_share(a: f32, b: f32, blend: f32) -> f32 {
    if blend > 0.0 {
        return max(blend - abs(a - b), 0.0) / blend;
    }
    return 0.0;
}

fn smooth_min(a: f32, b: f32, blend: f32) -> f32 {
    let share = smooth_share(a, b, blend);
    return min(a, b) - share * share * blend * SMOOTH_MIN_QUADRATIC_FACTOR;
}

fn box_exact(shape: FieldBox, point: vec2<f32>) -> ExactField {
    let half = shape.size * 0.5;
    let local = point - shape.origin - half;
    let side = select(vec2<f32>(-1.0), vec2<f32>(1.0), local > vec2<f32>(0.0));
    var radius = shape.radii.x;
    if local.x > 0.0 {
        radius = select(shape.radii.y, shape.radii.z, local.y > 0.0);
    } else {
        radius = select(shape.radii.x, shape.radii.w, local.y > 0.0);
    }
    let q = abs(local) - half + radius;
    let outside = max(q, vec2<f32>(0.0));
    let outside_length = length(outside);
    var gradient = select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), q.x > q.y);
    if outside_length > 0.0 {
        gradient = outside / outside_length;
    }
    return ExactField(gradient * side, min(max(q.x, q.y), 0.0) + outside_length - radius);
}

fn exact_smooth_union(a: ExactField, b: ExactField, blend: f32) -> ExactField {
    let a_nearer = a.distance < b.distance;
    let near = select(b.gradient, a.gradient, a_nearer);
    let far = select(a.gradient, b.gradient, a_nearer);
    let share = smooth_share(a.distance, b.distance, blend) * 0.5;
    return ExactField(mix(near, far, share), smooth_min(a.distance, b.distance, blend));
}

fn exact_farther(a: ExactField, b: ExactField) -> ExactField {
    if a.distance > b.distance {
        return a;
    }
    return b;
}
