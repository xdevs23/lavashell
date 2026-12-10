// SPDX-License-Identifier: GPL-3.0-only
fn segment_rows(segment: vec4<f32>) -> vec2<f32> {
    return vec2<f32>(min(segment.y, segment.w), max(segment.y, segment.w));
}

fn segment_edge(segment: vec4<f32>) -> Edge {
    return Edge(segment.x, segment.y, (segment.z - segment.x) / (segment.w - segment.y), 0.0, 0.0, 0.0);
}

fn winding_of(segment: vec4<f32>) -> i32 {
    return select(-1, 1, segment.y < segment.w);
}

fn path_region_edge(region: Region, index: u32) -> RegionEdge {
    let segment = frame_floats_at(region.at + 2u + index) - vec4<f32>(region.origin, region.origin);
    return RegionEdge(segment_edge(segment), segment_rows(segment), winding_of(segment));
}

fn path_tile(path: u32, origin: vec2<f32>) -> u32 {
    let header = frame_word(path + 1u);
    let tiles = header.xy;
    let cell = floor((origin + vec2<f32>(0.5) - frame_floats_at(path).xy) / f32(header.z));
    let at = vec2<u32>(clamp(cell, vec2<f32>(0.0), vec2<f32>(tiles - vec2<u32>(1u))));
    return frame_word(path + 2u + at.y * tiles.x + at.x).x;
}

fn path_region(path: u32, outside: bool, rule: u32, origin: vec2<f32>) -> Region {
    let tile = path_tile(path, origin);
    return Region(REGION_PATH, tile, outside, rule, bitcast<i32>(frame_word(tile + 1u).y), origin);
}
