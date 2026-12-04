// SPDX-License-Identifier: GPL-3.0-only
const REGION_CONVEX: u32 = 0u;
const REGION_PATH: u32 = 1u;
const HOLDS_NOWHERE: u32 = 0u;
const HOLDS_EVERYWHERE: u32 = 1u;
const HOLDS_IN_PART: u32 = 2u;
const WINDING_INSIDE_A_CONVEX_OUTLINE: i32 = 1;
const REGIONS_IN_A_MASK: u32 = 32u;
const F32_SIGNIFICAND_BITS: u32 = 24u;

struct Edge {
    x: f32,
    y: f32,
    slope: f32,
    width: f32,
    reach: f32,
    side: f32,
};

struct Regions {
    shape: vec4<u32>,
    clips: vec4<u32>,
    placement_clips: vec4<u32>,
    origin: vec2<f32>,
    device_origin: vec2<f32>,
    mask_capacity: u32,
};

struct Region {
    kind: u32,
    at: u32,
    outside: bool,
    rule: u32,
    winding_left_of_edges: i32,
    origin: vec2<f32>,
};

struct RegionEdge {
    edge: Edge,
    rows: vec2<f32>,
    winding: i32,
};

struct EdgeKey {
    x: f32,
    region: u32,
    index: u32,
};

struct Polynomial {
    powers_0_to_3: vec4<f32>,
    power_4: f32,
};

struct Curve {
    middle: Polynomial,
    has_radicand: bool,
    radicand: Polynomial,
};

struct Roots {
    values: vec4<f32>,
    count: u32,
};

fn intersect_rects(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(max(a.xy, b.xy), min(a.zw, b.zw));
}

fn is_empty_rect(rect: vec4<f32>) -> bool {
    return rect.z <= rect.x || rect.w <= rect.y;
}

fn is_line(edge: Edge) -> bool {
    return edge.side == 0.0;
}

fn edge_x(edge: Edge, at: f32) -> f32 {
    if (is_line(edge)) {
        return edge.x + (at - edge.y) * edge.slope;
    }
    let offset = clamp(at - edge.y, -edge.reach, edge.reach);
    return edge.x + edge.slope * offset + edge.side * edge.width * sqrt((edge.reach - offset) * (edge.reach + offset));
}

fn circle_column_integral(radius: f32, low: f32, high: f32) -> f32 {
    let squared = radius * radius;
    if (squared <= 0.0) {
        return 0.0;
    }
    let u = clamp(low, -radius, radius);
    let v = clamp(high, -radius, radius);
    let su = sqrt((radius - u) * (radius + u));
    let sv = sqrt((radius - v) * (radius + v));
    let chords = su + sv;
    let lean = select(0.0, u * (u + v) / chords, chords > 0.0);
    let swept = (v - u) * (sv - lean);
    let turned = (v - u) * (su + lean);
    let angle = precise_asin(clamp(turned / squared, -1.0, 1.0));
    return 0.5 * (swept + squared * angle);
}

fn edge_integral(edge: Edge, low: f32, high: f32) -> f32 {
    if (is_line(edge)) {
        return (high - low) * edge_x(edge, 0.5 * (low + high));
    }
    let start = low - edge.y;
    let end = high - edge.y;
    return (high - low) * (edge.x + edge.slope * (start + end) / 2.0)
        + edge.side * edge.width * circle_column_integral(edge.reach, start, end);
}

fn linear(constant: f32, slope: f32) -> Polynomial {
    return Polynomial(vec4<f32>(constant, slope, 0.0, 0.0), 0.0);
}

fn add(a: Polynomial, b: Polynomial) -> Polynomial {
    return Polynomial(a.powers_0_to_3 + b.powers_0_to_3, a.power_4 + b.power_4);
}

fn scaled(a: Polynomial, factor: f32) -> Polynomial {
    return Polynomial(a.powers_0_to_3 * factor, a.power_4 * factor);
}

fn multiply(a: Polynomial, b: Polynomial) -> Polynomial {
    let x = a.powers_0_to_3;
    let y = b.powers_0_to_3;
    return Polynomial(
        vec4<f32>(x.x * y.x, dot(x.xy, y.yx), dot(x.xyz, y.zyx), dot(x, y.wzyx)),
        dot(x.yzw, y.wzy) + x.x * b.power_4 + a.power_4 * y.x,
    );
}

fn is_linear(p: Polynomial) -> bool {
    return all(p.powers_0_to_3.zw == vec2<f32>(0.0)) && p.power_4 == 0.0;
}

fn value_at(p: Polynomial, t: f32) -> f32 {
    let c = p.powers_0_to_3;
    return (((p.power_4 * t + c.w) * t + c.z) * t + c.y) * t + c.x;
}

fn derivative(p: Polynomial) -> Polynomial {
    return Polynomial(vec4<f32>(p.powers_0_to_3.yzw, p.power_4) * vec4<f32>(1.0, 2.0, 3.0, 4.0), 0.0);
}

fn with_root(roots: Roots, root: f32) -> Roots {
    let slot = vec4<u32>(roots.count) == vec4<u32>(0u, 1u, 2u, 3u);
    return Roots(select(roots.values, vec4<f32>(root), slot), min(roots.count + 1u, 4u));
}

fn root_of_sign_change(p: Polynomial, start: f32, end: f32, start_value: f32) -> f32 {
    if (is_linear(p)) {
        return clamp(-p.powers_0_to_3.x / p.powers_0_to_3.y, start, end);
    }
    var low = start;
    var high = end;
    var low_value = start_value;
    for (var halving = 0u; halving < F32_SIGNIFICAND_BITS; halving++) {
        let middle = 0.5 * (low + high);
        let value = value_at(p, middle);
        if (value == 0.0) {
            return middle;
        }
        if ((value < 0.0) == (low_value < 0.0)) {
            low = middle;
            low_value = value;
        } else {
            high = middle;
        }
    }
    return 0.5 * (low + high);
}

fn with_sign_change_between(roots: Roots, p: Polynomial, start: f32, end: f32) -> Roots {
    let start_value = value_at(p, start);
    let end_value = value_at(p, end);
    if (!(start < end) || start_value == 0.0 || end_value == 0.0 || (start_value < 0.0) == (end_value < 0.0)) {
        return roots;
    }
    return with_root(roots, root_of_sign_change(p, start, end, start_value));
}

fn roots_between_turns(p: Polynomial, turns: Roots, end: f32) -> Roots {
    var roots = Roots(vec4<f32>(end), 0u);
    var start = 0.0;
    for (var piece = 0u; piece <= turns.count; piece++) {
        let piece_end = select(end, turns.values[min(piece, 3u)], piece < turns.count);
        roots = with_sign_change_between(roots, p, start, piece_end);
        start = piece_end;
    }
    return roots;
}

fn derivative_of_order(p: Polynomial, order: u32) -> Polynomial {
    var derived = p;
    for (var step = 0u; step < order; step++) {
        derived = derivative(derived);
    }
    return derived;
}

fn roots_between(p: Polynomial, end: f32) -> Roots {
    var roots = Roots(vec4<f32>(end), 0u);
    for (var orders_left = 4u; orders_left > 0u; orders_left--) {
        roots = roots_between_turns(derivative_of_order(p, orders_left - 1u), roots, end);
    }
    return roots;
}

fn curve_of(edge: Edge, origin: f32) -> Curve {
    let none = linear(0.0, 0.0);
    if (is_line(edge)) {
        return Curve(linear(edge.x + (origin - edge.y) * edge.slope, edge.slope), false, none);
    }
    let offset = linear(origin - edge.y, 1.0);
    let middle = add(linear(edge.x, 0.0), scaled(offset, edge.slope));
    let radicand = scaled(add(linear(edge.reach * edge.reach, 0.0), scaled(multiply(offset, offset), -1.0)), edge.width * edge.width);
    return Curve(middle, true, radicand);
}

fn first_crossing(a: Edge, b: Edge, low: f32, high: f32) -> f32 {
    let first = curve_of(a, low);
    let second = curve_of(b, low);
    let gap = add(first.middle, scaled(second.middle, -1.0));
    let gap_squared = multiply(gap, gap);
    var polynomial = gap;
    if (first.has_radicand && second.has_radicand) {
        let squared = add(add(second.radicand, scaled(first.radicand, -1.0)), scaled(gap_squared, -1.0));
        polynomial = add(scaled(multiply(gap_squared, first.radicand), 4.0), scaled(multiply(squared, squared), -1.0));
    } else if (first.has_radicand || second.has_radicand) {
        var radicand = second.radicand;
        if (first.has_radicand) {
            radicand = first.radicand;
        }
        polynomial = add(gap_squared, scaled(radicand, -1.0));
    }
    let roots = roots_between(polynomial, high - low);
    let at = vec4<f32>(low) + roots.values;
    let moves_past_low = roots.values > vec4<f32>(0.0) & bitcast<vec4<u32>>(at) != bitcast<vec4<u32>>(vec4<f32>(low));
    let found = vec4<u32>(0u, 1u, 2u, 3u) < vec4<u32>(roots.count) & moves_past_low & at < vec4<f32>(high);
    let crossings = select(vec4<f32>(high), at, found);
    return min(min(crossings.x, crossings.y), min(crossings.z, crossings.w));
}

fn outline_bounds(outline: u32, origin: vec2<f32>) -> vec4<f32> {
    return outline_at(outline) - vec4<f32>(origin, origin);
}

fn edge_count(region: Region) -> u32 {
    return outline_words[region.at + 1u].x;
}

fn inscribed_band_count(region: Region) -> u32 {
    return select(0u, outline_words[region.at + 1u].y, region.kind == REGION_CONVEX);
}

fn inscribed_band(region: Region, index: u32) -> vec4<f32> {
    return outline_bounds(region.at + 2u + 2u * edge_count(region) + index, region.origin);
}

fn piece_rows(outline: u32, piece: u32, origin: vec2<f32>) -> vec2<f32> {
    return outline_at(outline + 2u + 2u * piece).xy - vec2<f32>(origin.y);
}

fn piece_edge(outline: u32, piece: u32, origin: vec2<f32>) -> Edge {
    let head = outline_at(outline + 2u + 2u * piece);
    let tail = outline_at(outline + 3u + 2u * piece);
    return Edge(head.w - origin.x, tail.x - origin.y, tail.y, tail.z, tail.w, head.z);
}

fn segment_rows(segment: vec4<f32>) -> vec2<f32> {
    return vec2<f32>(min(segment.y, segment.w), max(segment.y, segment.w));
}

fn segment_edge(segment: vec4<f32>) -> Edge {
    return Edge(segment.x, segment.y, (segment.z - segment.x) / (segment.w - segment.y), 0.0, 0.0, 0.0);
}

fn winding_of(segment: vec4<f32>) -> i32 {
    return select(-1, 1, segment.y < segment.w);
}

fn is_inside(rule: u32, winding: i32) -> bool {
    if (rule == FILL_EVEN_ODD) {
        return winding % 2 != 0;
    }
    return winding != 0;
}

fn region_edge(region: Region, index: u32) -> RegionEdge {
    if (region.kind == REGION_PATH) {
        let segment = outline_at(region.at + 2u + index) - vec4<f32>(region.origin, region.origin);
        return RegionEdge(segment_edge(segment), segment_rows(segment), winding_of(segment));
    }
    return RegionEdge(piece_edge(region.at, index, region.origin), piece_rows(region.at, index, region.origin), 1);
}

fn region_holds(region: Region, winding: i32) -> bool {
    return is_inside(region.rule, winding) != region.outside;
}

fn path_tile(path: u32, origin: vec2<f32>) -> u32 {
    let tiles = outline_words[path + 1u].xy;
    let cell = floor((origin + vec2<f32>(0.5) - outline_at(path).xy) / PATH_TILE_PIXELS);
    let at = vec2<u32>(clamp(cell, vec2<f32>(0.0), vec2<f32>(tiles - vec2<u32>(1u))));
    return outline_words[path + 2u + at.y * tiles.x + at.x].x;
}

fn path_region(path: u32, outside: bool, rule: u32, origin: vec2<f32>) -> Region {
    let tile = path_tile(path, origin);
    return Region(REGION_PATH, tile, outside, rule, bitcast<i32>(outline_words[tile + 1u].y), origin);
}

fn convex_region(outline: u32, outside: bool, origin: vec2<f32>) -> Region {
    return Region(REGION_CONVEX, outline, outside, FILL_EVEN_ODD, 0, origin);
}

fn shape_region_count(shape: vec4<u32>) -> u32 {
    switch shape.x {
        case SHAPE_ROUNDED_RECT, SHAPE_PATH: {
            return 1u;
        }
        case SHAPE_BAND: {
            return 2u;
        }
        case SHAPE_SHADOW: {
            return select(0u, 1u, shape.w == SHADOW_CUT);
        }
        default: {
            return 0u;
        }
    }
}

fn shape_region(shape: vec4<u32>, index: u32, origin: vec2<f32>) -> Region {
    switch shape.x {
        case SHAPE_PATH: {
            return path_region(shape.y, false, shape.z, origin);
        }
        case SHAPE_BAND: {
            return convex_region(select(shape.y, shape.z, index == 1u), index == 1u, origin);
        }
        case SHAPE_SHADOW: {
            return convex_region(shape.y, true, origin);
        }
        default: {
            return convex_region(shape.y, false, origin);
        }
    }
}

fn convex_clip_count(clips: vec4<u32>) -> u32 {
    return select(0u, clips.y, clips.z != 0u);
}

fn outline_clip_count(clips: vec4<u32>) -> u32 {
    return select(0u, outline_words[clips.w].x, clips.z != 0u);
}

fn convex_clip(clips: vec4<u32>, index: u32, origin: vec2<f32>) -> Region {
    return convex_region(outline_words[clips.x + index].x, false, origin);
}

fn outline_clip(clips: vec4<u32>, index: u32, origin: vec2<f32>) -> Region {
    let entry = outline_words[clips.w + 1u + index];
    let outside = entry.z == CLIP_OUTSIDE;
    if (entry.x == CLIP_OUTLINE_PATH) {
        return path_region(entry.y, outside, entry.w, origin);
    }
    return convex_region(entry.y, outside, origin);
}

fn region_count(regions: Regions) -> u32 {
    return shape_region_count(regions.shape)
        + convex_clip_count(regions.clips) + convex_clip_count(regions.placement_clips)
        + outline_clip_count(regions.clips) + outline_clip_count(regions.placement_clips);
}

fn region_at(regions: Regions, index: u32) -> Region {
    var at = index;
    let shapes = shape_region_count(regions.shape);
    if (at < shapes) {
        return shape_region(regions.shape, at, regions.origin);
    }
    at -= shapes;
    let inner = convex_clip_count(regions.clips);
    if (at < inner) {
        return convex_clip(regions.clips, at, regions.origin);
    }
    at -= inner;
    let around = convex_clip_count(regions.placement_clips);
    if (at < around) {
        return convex_clip(regions.placement_clips, at, regions.device_origin);
    }
    at -= around;
    let inner_outlines = outline_clip_count(regions.clips);
    if (at < inner_outlines) {
        return outline_clip(regions.clips, at, regions.origin);
    }
    return outline_clip(regions.placement_clips, at - inner_outlines, regions.device_origin);
}

fn mask_capacity(shape: vec4<u32>) -> u32 {
    return select(REGIONS_IN_A_MASK, REGIONS_IN_A_MASK - 1u, shape.x == SHAPE_RECT);
}

fn swept_bit(regions: Regions, index: u32) -> u32 {
    return select(0u, 1u << index, index < regions.mask_capacity);
}

fn is_swept(regions: Regions, swept: u32, index: u32) -> bool {
    return index >= regions.mask_capacity || (swept & (1u << index)) != 0u;
}

fn covers_strip(rows: vec2<f32>, strip: vec2<f32>) -> bool {
    return rows.x < rows.y && rows.x <= strip.x && strip.y <= rows.y;
}

fn precedes(a: EdgeKey, b: EdgeKey) -> bool {
    if (a.x != b.x) {
        return a.x < b.x;
    }
    if (a.region != b.region) {
        return a.region < b.region;
    }
    return a.index < b.index;
}

fn x_range(edge: Edge, top: f32, bottom: f32) -> vec2<f32> {
    let top_x = edge_x(edge, top);
    let bottom_x = edge_x(edge, bottom);
    var range = vec2<f32>(min(top_x, bottom_x), max(top_x, bottom_x));
    let stretch = length(vec2<f32>(edge.slope, edge.width));
    if (!is_line(edge) && stretch > 0.0) {
        let turn = edge.y + edge.side * edge.slope * edge.reach / stretch;
        let turn_x = edge_x(edge, clamp(turn, top, bottom));
        range = vec2<f32>(min(range.x, turn_x), max(range.y, turn_x));
    }
    return range;
}

fn is_beyond(reach: vec2<f32>, span: vec2<f32>) -> bool {
    return reach.x >= span.y;
}

fn is_left_of(reach: vec2<f32>, span: vec2<f32>) -> bool {
    return reach.y <= span.x;
}

fn enters(reach: vec2<f32>, span: vec2<f32>) -> bool {
    return !is_left_of(reach, span) && !is_beyond(reach, span);
}

fn can_cross(first: vec2<f32>, second: vec2<f32>) -> bool {
    return max(first.x, second.x) <= min(first.y, second.y);
}

fn column_crossings(edge: Edge, column: f32, top: f32, bottom: f32) -> vec2<f32> {
    var crossings = vec2<f32>(bottom);
    if (is_line(edge)) {
        if (edge.slope != 0.0) {
            crossings.x = edge.y + (column - edge.x) / edge.slope;
        }
    } else {
        let gap = column - edge.x;
        let squared = edge.slope * edge.slope + edge.width * edge.width;
        let discriminant = squared * edge.reach * edge.reach - gap * gap;
        if (squared > 0.0 && discriminant >= 0.0) {
            let root = edge.width * sqrt(discriminant);
            crossings = edge.y + (vec2<f32>(gap * edge.slope) + vec2<f32>(-root, root)) / squared;
        }
    }
    return select(vec2<f32>(bottom), crossings, crossings > vec2<f32>(top) & crossings < vec2<f32>(bottom));
}

fn sorted(values: vec4<f32>) -> vec4<f32> {
    let pairs = vec4<f32>(min(values.xz, values.yw), max(values.xz, values.yw));
    let outer = vec4<f32>(min(pairs.xz, pairs.yw), max(pairs.xz, pairs.yw));
    return vec4<f32>(outer.x, min(outer.y, outer.z), max(outer.y, outer.z), outer.w);
}

fn area_left_of_within(edge: Edge, top: f32, bottom: f32, span: vec2<f32>) -> f32 {
    let splits = sorted(vec4<f32>(column_crossings(edge, span.x, top, bottom), column_crossings(edge, span.y, top, bottom)));
    let lows = vec4<f32>(top, splits.xyz);
    var area = 0.0;
    for (var piece = 0u; piece < 5u; piece++) {
        let low = select(splits.w, lows[min(piece, 3u)], piece < 4u);
        let high = select(bottom, splits[min(piece, 3u)], piece < 4u);
        let x = edge_x(edge, 0.5 * (low + high));
        if (x >= span.y) {
            area += (span.y - span.x) * (high - low);
        } else if (x > span.x) {
            area += edge_integral(edge, low, high) - span.x * (high - low);
        }
    }
    return area;
}

fn lies_in_inscribed_band(region: Region, domain: vec4<f32>) -> bool {
    for (var index = 0u; index < inscribed_band_count(region); index++) {
        let band = inscribed_band(region, index);
        if (all(band.xy <= domain.xy) && all(domain.zw <= band.zw)) {
            return true;
        }
    }
    return false;
}

fn region_over_domain(region: Region, domain: vec4<f32>) -> u32 {
    if (lies_in_inscribed_band(region, domain)) {
        return select(HOLDS_NOWHERE, HOLDS_EVERYWHERE, region_holds(region, WINDING_INSIDE_A_CONVEX_OUTLINE));
    }
    var winding = region.winding_left_of_edges;
    for (var index = 0u; index < edge_count(region); index++) {
        let crossing = region_edge(region, index);
        if (crossing.rows.x >= crossing.rows.y || crossing.rows.y <= domain.y || crossing.rows.x >= domain.w) {
            continue;
        }
        let reach = x_range(crossing.edge, max(crossing.rows.x, domain.y), min(crossing.rows.y, domain.w));
        if (is_beyond(reach, domain.xz)) {
            continue;
        }
        if (!is_left_of(reach, domain.xz) || crossing.rows.x > domain.y || crossing.rows.y < domain.w) {
            return HOLDS_IN_PART;
        }
        winding += crossing.winding;
    }
    return select(HOLDS_NOWHERE, HOLDS_EVERYWHERE, region_holds(region, winding));
}

fn next_event(regions: Regions, swept: u32, count: u32, span: vec2<f32>, top: f32, before: f32) -> f32 {
    var next = before;
    for (var first_region = 0u; first_region < count; first_region++) {
        if (!is_swept(regions, swept, first_region)) {
            continue;
        }
        let region = region_at(regions, first_region);
        for (var index = 0u; index < edge_count(region); index++) {
            let first = region_edge(region, index);
            if (first.rows.x >= first.rows.y || first.rows.y <= top || first.rows.x >= next) {
                continue;
            }
            if (is_beyond(x_range(first.edge, max(first.rows.x, top), min(first.rows.y, next)), span)) {
                continue;
            }
            if (first.rows.x > top) {
                next = first.rows.x;
                continue;
            }
            next = min(next, first.rows.y);
            let first_reach = x_range(first.edge, top, next);
            if (is_left_of(first_reach, span)) {
                continue;
            }
            let skips_own_pieces = region.kind == REGION_CONVEX;
            for (var second_region = first_region; second_region < count; second_region++) {
                if ((second_region == first_region && skips_own_pieces) || !is_swept(regions, swept, second_region)) {
                    continue;
                }
                let other = region_at(regions, second_region);
                let start = select(0u, index + 1u, second_region == first_region);
                for (var second_index = start; second_index < edge_count(other); second_index++) {
                    let second = region_edge(other, second_index);
                    if (second.rows.x >= second.rows.y || second.rows.x > top || second.rows.y <= top) {
                        continue;
                    }
                    let second_reach = x_range(second.edge, top, next);
                    if (enters(second_reach, span) && can_cross(first_reach, second_reach)) {
                        next = first_crossing(first.edge, second.edge, top, next);
                    }
                }
            }
        }
    }
    return next;
}

fn holds_right_of_span(regions: Regions, swept: u32, count: u32, span: vec2<f32>, strip: vec2<f32>) -> bool {
    var holds = true;
    for (var region_index = 0u; region_index < count; region_index++) {
        if (!is_swept(regions, swept, region_index)) {
            continue;
        }
        let region = region_at(regions, region_index);
        var winding = region.winding_left_of_edges;
        for (var index = 0u; index < edge_count(region); index++) {
            let crossing = region_edge(region, index);
            if (covers_strip(crossing.rows, strip) && !is_beyond(x_range(crossing.edge, strip.x, strip.y), span)) {
                winding += crossing.winding;
            }
        }
        holds = holds && region_holds(region, winding);
    }
    return holds;
}

fn holds_around(regions: Regions, swept: u32, count: u32, span: vec2<f32>, strip: vec2<f32>, key: EdgeKey, own_winding: i32) -> vec2<bool> {
    let middle = 0.5 * (strip.x + strip.y);
    var before = true;
    var after = true;
    for (var region_index = 0u; region_index < count; region_index++) {
        if (!is_swept(regions, swept, region_index)) {
            continue;
        }
        let region = region_at(regions, region_index);
        var winding = region.winding_left_of_edges;
        for (var index = 0u; index < edge_count(region); index++) {
            let crossing = region_edge(region, index);
            if (!covers_strip(crossing.rows, strip)) {
                continue;
            }
            let reach = x_range(crossing.edge, strip.x, strip.y);
            if (is_left_of(reach, span)
                || (enters(reach, span) && precedes(EdgeKey(edge_x(crossing.edge, middle), region_index, index), key))) {
                winding += crossing.winding;
            }
        }
        let held = region_holds(region, winding);
        before = before && held;
        after = after && select(held, region_holds(region, winding + own_winding), region_index == key.region);
    }
    return vec2<bool>(before, after);
}

fn strip_area(regions: Regions, swept: u32, count: u32, span: vec2<f32>, strip: vec2<f32>) -> f32 {
    let middle = 0.5 * (strip.x + strip.y);
    let full = (span.y - span.x) * (strip.y - strip.x);
    var area = select(0.0, full, holds_right_of_span(regions, swept, count, span, strip));
    for (var region_index = 0u; region_index < count; region_index++) {
        if (!is_swept(regions, swept, region_index)) {
            continue;
        }
        let region = region_at(regions, region_index);
        for (var index = 0u; index < edge_count(region); index++) {
            let crossing = region_edge(region, index);
            if (!covers_strip(crossing.rows, strip) || !enters(x_range(crossing.edge, strip.x, strip.y), span)) {
                continue;
            }
            let key = EdgeKey(edge_x(crossing.edge, middle), region_index, index);
            let holds = holds_around(regions, swept, count, span, strip, key, crossing.winding);
            if (holds.x != holds.y) {
                let left_of_edge = area_left_of_within(crossing.edge, strip.x, strip.y, span);
                area += select(-left_of_edge, left_of_edge, holds.x);
            }
        }
    }
    return area;
}

fn saturating_product(first: u32, second: u32) -> u32 {
    let product = first * second;
    return select(product, 0xffffffffu, first != 0u && product / first != second);
}

fn covered_area(regions: Regions, pixel: vec4<f32>) -> f32 {
    var domain = pixel;
    let count = region_count(regions);
    for (var index = 0u; index < count; index++) {
        let region = region_at(regions, index);
        if (!region.outside) {
            domain = intersect_rects(domain, outline_bounds(region.at, region.origin));
        }
    }
    if (is_empty_rect(domain)) {
        return 0.0;
    }
    var swept = 0u;
    var edges = 0u;
    for (var index = 0u; index < count; index++) {
        let region = region_at(regions, index);
        let over = region_over_domain(region, domain);
        if (over == HOLDS_NOWHERE) {
            return 0.0;
        }
        if (over == HOLDS_IN_PART || index >= regions.mask_capacity) {
            swept |= swept_bit(regions, index);
            edges += edge_count(region);
        }
    }
    let span = domain.xz;
    if (edges == 0u) {
        return (span.y - span.x) * (domain.w - domain.y);
    }
    let events_of_each_edge = 2u * edges;
    let strips = saturating_product(events_of_each_edge, edges + 1u);
    var area = 0.0;
    var top = domain.y;
    for (var strip = 0u; top < domain.w && strip < strips; strip++) {
        let event = next_event(regions, swept, count, span, top, domain.w);
        let bottom = select(domain.w, event, event > top && strip + 1u < strips);
        area += strip_area(regions, swept, count, span, vec2<f32>(top, bottom));
        top = bottom;
    }
    return area;
}
