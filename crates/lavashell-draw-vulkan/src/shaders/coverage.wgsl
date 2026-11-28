// SPDX-License-Identifier: GPL-3.0-only
const NO_OUTLINE: u32 = 0xffffffffu;
const NO_SEGMENT: u32 = 0xffffffffu;

struct Edge {
    x: f32,
    y: f32,
    slope: f32,
    width: f32,
    reach: f32,
    side: f32,
};

struct Span {
    found: bool,
    left: Edge,
    right: Edge,
};

struct Regions {
    first: u32,
    second: u32,
    clips_at: u32,
    clip_count: u32,
};

struct Window {
    left: f32,
    right: f32,
    has_interval: bool,
    interval: Span,
    regions: Regions,
    origin: vec2<f32>,
    middle: f32,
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

fn vertical_edge(x: f32) -> Edge {
    return Edge(x, 0.0, 0.0, 0.0, 0.0, 0.0);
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

fn roots_with_turns(p: Polynomial, low: f32, high: f32, turns: Roots) -> Roots {
    var roots = Roots(0u, array<f32, 4>(0.0, 0.0, 0.0, 0.0));
    let order = degree(p);
    if (order == 1) {
        let root = -p.coefficients[0] / p.coefficients[1];
        if (low < root && root < high) {
            roots.values[0] = root;
            roots.count = 1u;
        }
    } else if (order > 1) {
        var previous = low;
        for (var turn = 0u; turn < turns.count; turn++) {
            sign_change_between(p, previous, turns.values[turn], &roots);
            previous = turns.values[turn];
        }
        sign_change_between(p, previous, high, &roots);
    }
    return roots;
}

fn roots_between(p: Polynomial, low: f32, high: f32) -> Roots {
    let first = derivative(p);
    let second = derivative(first);
    let third = derivative(second);
    let none = Roots(0u, array<f32, 4>(0.0, 0.0, 0.0, 0.0));
    let third_roots = roots_with_turns(third, low, high, none);
    let second_roots = roots_with_turns(second, low, high, third_roots);
    let first_roots = roots_with_turns(first, low, high, second_roots);
    return roots_with_turns(p, low, high, first_roots);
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
    var polynomial = gap;
    if (first.has_radicand && second.has_radicand) {
        let squared = add(add(second.radicand, scaled(first.radicand, -1.0)), scaled(multiply(gap, gap), -1.0));
        polynomial = add(scaled(multiply(multiply(gap, gap), first.radicand), 4.0), scaled(multiply(squared, squared), -1.0));
    } else if (first.has_radicand) {
        polynomial = add(multiply(gap, gap), scaled(first.radicand, -1.0));
    } else if (second.has_radicand) {
        polynomial = add(multiply(gap, gap), scaled(second.radicand, -1.0));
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

fn piece_count(outline: u32) -> u32 {
    return outline_words[outline + 1u].x;
}

fn piece_rows(outline: u32, piece: u32, origin: vec2<f32>) -> vec2<f32> {
    return outline_at(outline + 2u + 2u * piece).xy - vec2<f32>(origin.y);
}

fn piece_edge(outline: u32, piece: u32, origin: vec2<f32>) -> Edge {
    let head = outline_at(outline + 2u + 2u * piece);
    let tail = outline_at(outline + 3u + 2u * piece);
    return Edge(head.w - origin.x, tail.x - origin.y, tail.y, tail.z, tail.w, head.z);
}

fn span_at(outline: u32, y: f32, origin: vec2<f32>) -> Span {
    var found = 0u;
    var first: Edge;
    var second: Edge;
    let count = piece_count(outline);
    for (var piece = 0u; piece < count && found < 2u; piece++) {
        let rows = piece_rows(outline, piece, origin);
        if (rows.x < y && y < rows.y) {
            if (found == 0u) {
                first = piece_edge(outline, piece, origin);
            } else {
                second = piece_edge(outline, piece, origin);
            }
            found += 1u;
        }
    }
    if (found < 2u) {
        return Span(false, first, first);
    }
    if (edge_x(first, y) <= edge_x(second, y)) {
        return Span(true, first, second);
    }
    return Span(true, second, first);
}

fn shape_count(regions: Regions) -> u32 {
    return select(0u, 1u, regions.first != NO_OUTLINE) + select(0u, 1u, regions.second != NO_OUTLINE);
}

fn region_count(regions: Regions) -> u32 {
    return shape_count(regions) + regions.clip_count;
}

fn region_outline(regions: Regions, region: u32) -> u32 {
    let shapes = shape_count(regions);
    if (region < shapes) {
        return select(regions.second, regions.first, region == 0u);
    }
    return outline_words[regions.clips_at + region - shapes].x;
}

fn regions_cross(regions: Regions, y: f32, origin: vec2<f32>) -> bool {
    for (var region = 0u; region < region_count(regions); region++) {
        if (!span_at(region_outline(regions, region), y, origin).found) {
            return false;
        }
    }
    return true;
}

fn next_break(regions: Regions, origin: vec2<f32>, after: f32, before: f32) -> f32 {
    var next = before;
    for (var region = 0u; region < region_count(regions); region++) {
        let outline = region_outline(regions, region);
        for (var piece = 0u; piece < piece_count(outline); piece++) {
            let rows = piece_rows(outline, piece, origin);
            if (rows.x > after && rows.x < next) {
                next = rows.x;
            }
            if (rows.y > after && rows.y < next) {
                next = rows.y;
            }
        }
    }
    return next;
}

fn span_total(window: Window) -> u32 {
    return 1u + select(0u, 1u, window.has_interval) + region_count(window.regions);
}

fn window_span(window: Window, index: u32) -> Span {
    if (index == 0u) {
        return Span(true, vertical_edge(window.left), vertical_edge(window.right));
    }
    if (window.has_interval) {
        if (index == 1u) {
            return window.interval;
        }
        return span_at(region_outline(window.regions, index - 2u), window.middle, window.origin);
    }
    return span_at(region_outline(window.regions, index - 1u), window.middle, window.origin);
}

fn window_edge(window: Window, index: u32) -> Edge {
    let spans = span_total(window);
    if (index < spans) {
        return window_span(window, index).left;
    }
    return window_span(window, index - spans).right;
}

fn window_is_its_domain(window: Window, low: f32, high: f32) -> bool {
    for (var index = 1u; index < span_total(window); index++) {
        let span = window_span(window, index);
        if (!is_line(span.left) || !is_line(span.right)) {
            return false;
        }
        if (max(edge_x(span.left, low), edge_x(span.left, high)) > window.left) {
            return false;
        }
        if (min(edge_x(span.right, low), edge_x(span.right, high)) < window.right) {
            return false;
        }
    }
    return true;
}

fn strip_area(window: Window, top: f32, bottom: f32) -> f32 {
    let middle = 0.5 * (top + bottom);
    var left = vertical_edge(window.left);
    var right = vertical_edge(window.right);
    var left_x = window.left;
    var right_x = window.right;
    for (var index = 1u; index < span_total(window); index++) {
        let span = window_span(window, index);
        let span_left = edge_x(span.left, middle);
        if (span_left >= left_x) {
            left = span.left;
            left_x = span_left;
        }
        let span_right = edge_x(span.right, middle);
        if (span_right < right_x) {
            right = span.right;
            right_x = span_right;
        }
    }
    if (right_x > left_x) {
        return edge_integral(right, top, bottom) - edge_integral(left, top, bottom);
    }
    return 0.0;
}

fn area_between(window: Window, low: f32, high: f32) -> f32 {
    if (window_is_its_domain(window, low, high)) {
        return (window.right - window.left) * (high - low);
    }
    let edges = 2u * span_total(window);
    var area = 0.0;
    var top = low;
    loop {
        var bottom = high;
        for (var first = 0u; first < edges; first++) {
            let edge = window_edge(window, first);
            for (var second = first + 1u; second < edges; second++) {
                bottom = first_crossing(edge, window_edge(window, second), top, bottom);
            }
        }
        area += strip_area(window, top, bottom);
        if (bottom >= high) {
            break;
        }
        top = bottom;
    }
    return area;
}

fn convex_area(domain_in: vec4<f32>, origin: vec2<f32>, regions: Regions) -> f32 {
    var domain = domain_in;
    for (var region = 0u; region < region_count(regions); region++) {
        domain = intersect_rects(domain, outline_bounds(region_outline(regions, region), origin));
        if (is_empty_rect(domain)) {
            return 0.0;
        }
    }
    let no_interval = Span(false, vertical_edge(0.0), vertical_edge(0.0));
    var area = 0.0;
    var top = domain.y;
    loop {
        let bottom = next_break(regions, origin, top, domain.w);
        let middle = 0.5 * (top + bottom);
        if (regions_cross(regions, middle, origin)) {
            let window = Window(domain.x, domain.z, false, no_interval, regions, origin, middle);
            area += area_between(window, top, bottom);
        }
        if (bottom >= domain.w) {
            break;
        }
        top = bottom;
    }
    return area;
}

fn path_segment(path: u32, segment: u32, origin: vec2<f32>) -> vec4<f32> {
    return outline_at(path + 2u + segment) - vec4<f32>(origin, origin);
}

fn segment_rows(segment: vec4<f32>) -> vec2<f32> {
    return vec2<f32>(min(segment.y, segment.w), max(segment.y, segment.w));
}

fn segment_edge(segment: vec4<f32>) -> Edge {
    return Edge(segment.x, segment.y, (segment.z - segment.x) / (segment.w - segment.y), 0.0, 0.0, 0.0);
}

fn segment_is_active(segment: vec4<f32>, top: f32, bottom: f32) -> bool {
    let rows = segment_rows(segment);
    return rows.x < rows.y && rows.y > top && rows.x < bottom;
}

fn segments_meet_before(a: vec4<f32>, b: vec4<f32>, after: f32, before: f32) -> f32 {
    let along_a = a.zw - a.xy;
    let along_b = b.zw - b.xy;
    let denominator = along_a.x * along_b.y - along_a.y * along_b.x;
    if (denominator == 0.0) {
        return before;
    }
    let between = b.xy - a.xy;
    let t = (between.x * along_b.y - between.y * along_b.x) / denominator;
    let u = (between.x * along_a.y - between.y * along_a.x) / denominator;
    let y = a.y + t * along_a.y;
    if (t >= 0.0 && t <= 1.0 && u >= 0.0 && u <= 1.0 && y > after && y < before) {
        return y;
    }
    return before;
}

fn next_path_event(path: u32, count: u32, origin: vec2<f32>, band: vec2<f32>, after: f32, clips: Regions) -> f32 {
    var next = next_break(clips, origin, after, band.y);
    for (var index = 0u; index < count; index++) {
        let segment = path_segment(path, index, origin);
        if (!segment_is_active(segment, band.x, band.y)) {
            continue;
        }
        for (var end = 0; end < 2; end++) {
            let y = select(segment.w, segment.y, end == 0);
            if (y > after && y < next) {
                next = y;
            }
        }
        for (var other = index + 1u; other < count; other++) {
            let second = path_segment(path, other, origin);
            if (segment_is_active(second, band.x, band.y)) {
                next = segments_meet_before(segment, second, after, next);
            }
        }
    }
    return next;
}

fn crosses_middle(segment: vec4<f32>, middle: f32, band: vec2<f32>) -> bool {
    let rows = segment_rows(segment);
    return segment_is_active(segment, band.x, band.y) && rows.x <= middle && middle < rows.y;
}

fn next_crossing(path: u32, count: u32, origin: vec2<f32>, band: vec2<f32>, middle: f32, after: u32, after_x: f32) -> u32 {
    var best = NO_SEGMENT;
    var best_x = 0.0;
    for (var index = 0u; index < count; index++) {
        let segment = path_segment(path, index, origin);
        if (!crosses_middle(segment, middle, band)) {
            continue;
        }
        let x = edge_x(segment_edge(segment), middle);
        let follows = after == NO_SEGMENT || x > after_x || (x == after_x && index > after);
        let precedes = best == NO_SEGMENT || x < best_x || (x == best_x && index < best);
        if (follows && precedes) {
            best = index;
            best_x = x;
        }
    }
    return best;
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

fn path_area(domain: vec4<f32>, origin: vec2<f32>, path: u32, rule: u32, clips: Regions) -> f32 {
    let count = outline_words[path + 1u].x;
    let band = domain.yw;
    var area = 0.0;
    var top = band.x;
    loop {
        let bottom = next_path_event(path, count, origin, band, top, clips);
        let middle = 0.5 * (top + bottom);
        if (regions_cross(clips, middle, origin)) {
            var winding = 0;
            var previous = next_crossing(path, count, origin, band, middle, NO_SEGMENT, 0.0);
            loop {
                if (previous == NO_SEGMENT) {
                    break;
                }
                let segment = path_segment(path, previous, origin);
                let previous_x = edge_x(segment_edge(segment), middle);
                let next = next_crossing(path, count, origin, band, middle, previous, previous_x);
                if (next == NO_SEGMENT) {
                    break;
                }
                winding += winding_of(segment);
                if (is_inside(rule, winding)) {
                    let interval = Span(true, segment_edge(segment), segment_edge(path_segment(path, next, origin)));
                    area += area_between(Window(domain.x, domain.z, true, interval, clips, origin, middle), top, bottom);
                }
                previous = next;
            }
        }
        if (bottom >= band.y) {
            break;
        }
        top = bottom;
    }
    return area;
}
