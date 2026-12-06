// SPDX-License-Identifier: GPL-3.0-only

struct LevelConstants {
    source_offset: vec2<u32>,
    source_size: vec2<u32>,
    destination_offset: vec2<u32>,
    destination_size: vec2<u32>,
};

@group(0) @binding(0) var source_level: texture_2d<f32>;

var<push_constant> level: LevelConstants;

fn level_texel(position: vec4<f32>) -> vec2<u32> {
    let pixel = max(vec2<u32>(floor(position.xy)), level.destination_offset);
    return min(pixel - level.destination_offset, level.destination_size - vec2<u32>(1u));
}

fn source_texel(at: vec2<u32>) -> vec4<f32> {
    let inside = min(at, level.source_size - vec2<u32>(1u));
    return textureLoad(source_level, vec2<i32>(level.source_offset + inside), 0);
}

fn covered_share(start: u32, end: u32, source: u32, halved: u32, side: u32) -> f32 {
    return f32(min(end, (source + 1u) * halved) - max(start, source * halved)) / f32(side);
}

@fragment
fn fs_halve_level(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let side = level.source_size;
    let halved = level.destination_size;
    let start = level_texel(position) * side;
    let end = start + side;
    let first = start / halved;
    let past = (end + halved - vec2<u32>(1u)) / halved;
    var sum = vec4<f32>(0.0);
    for (var row = first.y; row < past.y; row++) {
        let down = covered_share(start.y, end.y, row, halved.y, side.y);
        for (var column = first.x; column < past.x; column++) {
            let across = covered_share(start.x, end.x, column, halved.x, side.x);
            sum += source_texel(vec2<u32>(column, row)) * (across * down);
        }
    }
    return sum;
}

@fragment
fn fs_place_level(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return source_texel(level_texel(position));
}
