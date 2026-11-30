// SPDX-License-Identifier: GPL-3.0-only
const NO_REGION: u32 = 0xffffffffu;
const REGION_CONVEX: u32 = 0u;
const REGION_PATH: u32 = 1u;
const COLUMN_SPLITS: u32 = 6u;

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
};

struct Region {
    kind: u32,
    at: u32,
    outside: bool,
    rule: u32,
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
    coefficients: array<f32, 5>,
};

struct Curve {
    middle: Polynomial,
    has_radicand: bool,
    radicand: Polynomial,
};

struct Roots {
    count: u32,
    values: array<f32, 4>,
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
    let u = clamp(low, -radius, radius);
    let v = clamp(high, -radius, radius);
    let su = sqrt((radius - u) * (radius + u));
    let sv = sqrt((radius - v) * (radius + v));
    let squared = radius * radius;
    let angle = precise_asin(clamp((v * su - u * sv) / squared, -1.0, 1.0));
    return 0.5 * ((v * sv - u * su) + squared * angle);
}

fn edge_integral(edge: Edge, low: f32, high: f32) -> f32 {
    if (is_line(edge)) {
        return (high - low) * edge_x(edge, 0.5 * (low + high));
    }
    let start = low - edge.y;
    let end = high - edge.y;
    return edge.x * (high - low) + edge.slope * (end * end - start * start) / 2.0
        + edge.side * edge.width * circle_column_integral(edge.reach, start, end);
}

fn linear(constant: f32, slope: f32) -> Polynomial {
    return Polynomial(array<f32, 5>(constant, slope, 0.0, 0.0, 0.0));
}

fn add(a: Polynomial, b: Polynomial) -> Polynomial {
    var sum = a;
    for (var power = 0; power < 5; power++) {
        sum.coefficients[power] += b.coefficients[power];
    }
    return sum;
}

fn scaled(a: Polynomial, factor: f32) -> Polynomial {
    var product = a;
    for (var power = 0; power < 5; power++) {
        product.coefficients[power] *= factor;
    }
    return product;
}

fn multiply(a: Polynomial, b: Polynomial) -> Polynomial {
    var product = Polynomial(array<f32, 5>(0.0, 0.0, 0.0, 0.0, 0.0));
    for (var power = 0; power < 5; power++) {
        for (var first = 0; first <= power; first++) {
            product.coefficients[power] += a.coefficients[first] * b.coefficients[power - first];
        }
    }
    return product;
}

fn degree(p: Polynomial) -> i32 {
    for (var power = 4; power >= 0; power--) {
        if (p.coefficients[power] != 0.0) {
            return power;
        }
    }
    return -1;
}

fn value_at(p: Polynomial, t: f32) -> f32 {
    var value = 0.0;
    for (var power = 4; power >= 0; power--) {
        value = value * t + p.coefficients[power];
    }
    return value;
}

fn derivative(p: Polynomial) -> Polynomial {
    let c = p.coefficients;
    return Polynomial(array<f32, 5>(c[1], 2.0 * c[2], 3.0 * c[3], 4.0 * c[4], 0.0));
}

fn sign_change_between(p: Polynomial, low_in: f32, high_in: f32, roots: ptr<function, Roots>) {
    var low = low_in;
    var high = high_in;
    var low_value = value_at(p, low);
    let high_value = value_at(p, high);
    if (low_value == 0.0 || high_value == 0.0 || (low_value < 0.0) == (high_value < 0.0)) {
        return;
    }
    loop {
        let middle = 0.5 * (low + high);
        let value = value_at(p, middle);
        if (middle <= low || middle >= high || value == 0.0) {
            (*roots).values[(*roots).count] = middle;
            (*roots).count += 1u;
            return;
        }
        if ((value < 0.0) == (low_value < 0.0)) {
            low = middle;
            low_value = value;
        } else {
            high = middle;
        }
    }
}

fn roots_with_turns(p: Polynomial, order: i32, low: f32, high: f32, turns: Roots) -> Roots {
    var roots = Roots(0u, array<f32, 4>(0.0, 0.0, 0.0, 0.0));
    if (order == 1) {
        let root = -p.coefficients[0] / p.coefficients[1];
        if (low < root && root < high) {
            roots.values[0] = root;
            roots.count = 1u;
        }
    } else if (order > 1) {
        var previous = low;
        for (var turn = 0u; turn <= turns.count; turn++) {
            var next = high;
            if (turn < turns.count) {
                next = turns.values[turn];
            }
            sign_change_between(p, previous, next, &roots);
            previous = next;
        }
    }
    return roots;
}

fn roots_between(p: Polynomial, low: f32, high: f32) -> Roots {
    var roots = Roots(0u, array<f32, 4>(0.0, 0.0, 0.0, 0.0));
    let highest = degree(p);
    for (var order = highest - 1; order >= 0; order--) {
        var derived = p;
        for (var step = 0; step < order; step++) {
            derived = derivative(derived);
        }
        roots = roots_with_turns(derived, highest - order, low, high, roots);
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
    let roots = roots_between(polynomial, 0.0, high - low);
    var crossing = high;
    for (var index = 0u; index < roots.count; index++) {
        let at = low + roots.values[index];
        if (at > low && at < crossing) {
            crossing = at;
        }
    }
    return crossing;
}

fn outline_bounds(outline: u32, origin: vec2<f32>) -> vec4<f32> {
    return outline_at(outline) - vec4<f32>(origin, origin);
}

fn edge_count(region: Region) -> u32 {
    return outline_words[region.at + 1u].x;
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
            return Region(REGION_PATH, path_tile(shape.y, origin), false, shape.z, origin);
        }
        case SHAPE_BAND: {
            return Region(REGION_CONVEX, select(shape.y, shape.z, index == 1u), index == 1u, FILL_EVEN_ODD, origin);
        }
        case SHAPE_SHADOW: {
            return Region(REGION_CONVEX, shape.y, true, FILL_EVEN_ODD, origin);
        }
        default: {
            return Region(REGION_CONVEX, shape.y, false, FILL_EVEN_ODD, origin);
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
    return Region(REGION_CONVEX, outline_words[clips.x + index].x, false, FILL_EVEN_ODD, origin);
}

fn outline_clip(clips: vec4<u32>, index: u32, origin: vec2<f32>) -> Region {
    let entry = outline_words[clips.w + 1u + index];
    let outside = entry.z == CLIP_OUTSIDE;
    if (entry.x == CLIP_OUTLINE_PATH) {
        return Region(REGION_PATH, path_tile(entry.y, origin), outside, entry.w, origin);
    }
    return Region(REGION_CONVEX, entry.y, outside, FILL_EVEN_ODD, origin);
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
    if (!is_line(edge)) {
        let turn = edge.y + edge.side * edge.slope * edge.reach / length(vec2<f32>(edge.slope, edge.width));
        let turn_x = edge_x(edge, clamp(turn, top, bottom));
        range = vec2<f32>(min(range.x, turn_x), max(range.y, turn_x));
    }
    return range;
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
        if (discriminant >= 0.0) {
            let root = edge.width * sqrt(discriminant);
            crossings = edge.y + (vec2<f32>(gap * edge.slope) + vec2<f32>(-root, root)) / squared;
        }
    }
    return select(vec2<f32>(bottom), crossings, crossings > vec2<f32>(top) & crossings < vec2<f32>(bottom));
}

fn area_left_of_within(edge: Edge, top: f32, bottom: f32, span: vec2<f32>) -> f32 {
    let left = column_crossings(edge, span.x, top, bottom);
    let right = column_crossings(edge, span.y, top, bottom);
    var splits = array<f32, 6>(top, left.x, left.y, right.x, right.y, bottom);
    for (var sweep = 0u; sweep < COLUMN_SPLITS; sweep++) {
        for (var index = 1u; index < COLUMN_SPLITS; index++) {
            if (splits[index] < splits[index - 1u]) {
                let earlier = splits[index];
                splits[index] = splits[index - 1u];
                splits[index - 1u] = earlier;
            }
        }
    }
    var area = 0.0;
    for (var index = 1u; index < COLUMN_SPLITS; index++) {
        let low = splits[index - 1u];
        let high = splits[index];
        let x = edge_x(edge, 0.5 * (low + high));
        if (x >= span.y) {
            area += (span.y - span.x) * (high - low);
        } else if (x > span.x) {
            area += edge_integral(edge, low, high) - span.x * (high - low);
        }
    }
    return area;
}

fn next_event(regions: Regions, count: u32, top: f32, before: f32) -> f32 {
    var next = before;
    for (var first_region = 0u; first_region < count; first_region++) {
        let region = region_at(regions, first_region);
        for (var index = 0u; index < edge_count(region); index++) {
            let first = region_edge(region, index);
            if (first.rows.x >= first.rows.y || first.rows.y <= top || first.rows.x >= next) {
                continue;
            }
            if (first.rows.x > top) {
                next = first.rows.x;
                continue;
            }
            next = min(next, first.rows.y);
            let skips_own_pieces = region.kind == REGION_CONVEX;
            for (var second_region = first_region; second_region < count; second_region++) {
                if (second_region == first_region && skips_own_pieces) {
                    continue;
                }
                let other = region_at(regions, second_region);
                let start = select(0u, index + 1u, second_region == first_region);
                for (var second_index = start; second_index < edge_count(other); second_index++) {
                    let second = region_edge(other, second_index);
                    if (second.rows.x < second.rows.y && second.rows.x <= top && second.rows.y > top) {
                        next = first_crossing(first.edge, second.edge, top, next);
                    }
                }
            }
        }
    }
    return next;
}

fn leftmost_beyond(regions: Regions, count: u32, strip: vec2<f32>, right: f32) -> EdgeKey {
    let middle = 0.5 * (strip.x + strip.y);
    var leftmost = EdgeKey(0.0, NO_REGION, 0u);
    for (var region_index = 0u; region_index < count; region_index++) {
        let region = region_at(regions, region_index);
        for (var index = 0u; index < edge_count(region); index++) {
            let crossing = region_edge(region, index);
            if (!covers_strip(crossing.rows, strip) || x_range(crossing.edge, strip.x, strip.y).x < right) {
                continue;
            }
            let key = EdgeKey(edge_x(crossing.edge, middle), region_index, index);
            if (leftmost.region == NO_REGION || precedes(key, leftmost)) {
                leftmost = key;
            }
        }
    }
    return leftmost;
}

fn holds_around(regions: Regions, count: u32, strip: vec2<f32>, key: EdgeKey, own_winding: i32) -> vec2<bool> {
    let middle = 0.5 * (strip.x + strip.y);
    var before = true;
    var after = true;
    for (var region_index = 0u; region_index < count; region_index++) {
        let region = region_at(regions, region_index);
        var winding = 0;
        for (var index = 0u; index < edge_count(region); index++) {
            let crossing = region_edge(region, index);
            if (covers_strip(crossing.rows, strip) && precedes(EdgeKey(edge_x(crossing.edge, middle), region_index, index), key)) {
                winding += crossing.winding;
            }
        }
        let held = region_holds(region, winding);
        before = before && held;
        after = after && select(held, region_holds(region, winding + own_winding), region_index == key.region);
    }
    return vec2<bool>(before, after);
}

fn strip_area(regions: Regions, count: u32, span: vec2<f32>, strip: vec2<f32>, holds_beyond: bool) -> f32 {
    let middle = 0.5 * (strip.x + strip.y);
    let full = (span.y - span.x) * (strip.y - strip.x);
    let first_beyond = leftmost_beyond(regions, count, strip, span.y);
    var area = select(0.0, full, holds_beyond && first_beyond.region == NO_REGION);
    for (var region_index = 0u; region_index < count; region_index++) {
        let region = region_at(regions, region_index);
        for (var index = 0u; index < edge_count(region); index++) {
            let crossing = region_edge(region, index);
            if (!covers_strip(crossing.rows, strip)) {
                continue;
            }
            let reach = x_range(crossing.edge, strip.x, strip.y);
            let is_first_beyond = first_beyond.region == region_index && first_beyond.index == index;
            if (!is_first_beyond && (reach.y <= span.x || reach.x >= span.y)) {
                continue;
            }
            let key = EdgeKey(edge_x(crossing.edge, middle), region_index, index);
            let holds = holds_around(regions, count, strip, key, crossing.winding);
            if (is_first_beyond) {
                area += select(0.0, full, holds.x);
            } else if (holds.x != holds.y) {
                let left_of_edge = area_left_of_within(crossing.edge, strip.x, strip.y, span);
                area += select(-left_of_edge, left_of_edge, holds.x);
            }
        }
    }
    return area;
}

fn covered_area(regions: Regions, pixel: vec4<f32>) -> f32 {
    var domain = pixel;
    let count = region_count(regions);
    var holds_beyond = true;
    for (var index = 0u; index < count; index++) {
        let region = region_at(regions, index);
        if (!region.outside) {
            holds_beyond = false;
            domain = intersect_rects(domain, outline_bounds(region.at, region.origin));
        }
    }
    if (is_empty_rect(domain)) {
        return 0.0;
    }
    let span = domain.xz;
    var area = 0.0;
    var top = domain.y;
    loop {
        let bottom = next_event(regions, count, top, domain.w);
        area += strip_area(regions, count, span, vec2<f32>(top, bottom), holds_beyond);
        if (bottom >= domain.w) {
            break;
        }
        top = bottom;
    }
    return area;
}
