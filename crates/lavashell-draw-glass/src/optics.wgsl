// SPDX-License-Identifier: GPL-3.0-only
const LIGHT_DIRECTION: vec2<f32> = vec2<f32>(-0.6, -0.8);
const RIM_FALLOFF: f32 = 3.0;

struct Optics {
    refraction: f32,
    dispersion: f32,
    rim: f32,
};

fn carried(channel: f32, carrier_alpha: f32, alpha: f32) -> f32 {
    if carrier_alpha > 0.0 {
        return channel * alpha / carrier_alpha;
    }
    return 0.0;
}

fn refracted(optics: Optics, lens: LensField, rim_distance: f32, local: vec2<f32>) -> vec4<f32> {
    let strength = exp(min(lens.distance, 0.0) / lens.length);
    let along = lens.gradient * strength;
    let centre = program_input_at(local - along * optics.refraction);
    let red = program_input_at(local - along * (optics.refraction - optics.dispersion));
    let blue = program_input_at(local - along * (optics.refraction + optics.dispersion));
    let alpha = centre.a;
    let facing = max(dot(lens.gradient, LIGHT_DIRECTION), 0.0);
    let shine = facing * facing * facing * optics.rim * exp(-abs(rim_distance) / RIM_FALLOFF);
    return vec4<f32>(
        carried(red.r, red.a, alpha) + shine,
        centre.g + shine,
        carried(blue.b, blue.a, alpha) + shine,
        min(alpha + shine, 1.0),
    );
}
