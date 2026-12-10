// SPDX-License-Identifier: GPL-3.0-only
fn axis_corner_cut(
    raw_qx0: f32,
    raw_qx1: f32,
    raw_py0: f32,
    raw_py1: f32,
    rx: f32,
    ry: f32,
) -> f32 {
    let qx0 = clamp(raw_qx0, 0.0, rx);
    let qx1 = clamp(raw_qx1, qx0, rx);
    let py0 = clamp(raw_py0, 0.0, ry);
    let py1 = clamp(raw_py1, py0, ry);
    let box_area = (qx1 - qx0) * (py1 - py0);
    if (box_area <= 0.0) {
        return 0.0;
    }
    let one_minus_u0 = qx1 / rx;
    let one_minus_u1 = qx0 / rx;
    let one_minus_v0 = py1 / ry;
    let one_minus_v1 = py0 / ry;
    let u0 = (rx - qx1) / rx;
    let u1 = (rx - qx0) / rx;
    let v0 = (ry - py1) / ry;
    let v1 = (ry - py0) / ry;
    let inside1 = select(
        u1 * u1 <= one_minus_v1 * (1.0 + v1),
        v1 * v1 <= one_minus_u1 * (1.0 + u1),
        u1 >= v1,
    );
    if (inside1) {
        return 0.0;
    }
    let outside0 = select(
        u0 * u0 >= one_minus_v0 * (1.0 + v0),
        v0 * v0 >= one_minus_u0 * (1.0 + u0),
        u0 >= v0,
    );
    if (outside0) {
        return box_area;
    }
    let u_at_v0 = sqrt(max(0.0, one_minus_v0 * (1.0 + v0)));
    let u_at_v1 = sqrt(max(0.0, one_minus_v1 * (1.0 + v1)));
    let q_at_v0 = rx * (v0 * v0 / (1.0 + u_at_v0));
    let q_at_v1 = rx * (v1 * v1 / (1.0 + u_at_v1));
    let hits_v0 = q_at_v0 > qx0;
    let q_lo = clamp(select(qx0, q_at_v0, hits_v0), qx0, qx1);
    let u_hi = select(u1, u_at_v0, hits_v0);
    let y_hi = select(sqrt(max(0.0, one_minus_u1 * (1.0 + u1))), v0, hits_v0);
    let h1_raw = select(
        select(
            ry * y_hi - (ry - py1),
            py1 - ry * (u_hi * u_hi / (1.0 + y_hi)),
            y_hi > 0.5,
        ),
        0.0,
        hits_v0,
    );
    let hits_v1 = q_at_v1 < qx1;
    let q_hi = clamp(select(qx1, q_at_v1, hits_v1), q_lo, qx1);
    let clipped_at_v1 = hits_v1 && q_at_v1 > q_lo;
    let u_lo = select(u0, u_at_v1, clipped_at_v1);
    let y_lo = select(sqrt(max(0.0, one_minus_u0 * (1.0 + u0))), v1, clipped_at_v1);
    let box_h = py1 - py0;
    let h0_raw = select(
        select(
            ry * y_lo - (ry - py1),
            py1 - ry * (u_lo * u_lo / (1.0 + y_lo)),
            y_lo > 0.5,
        ),
        box_h,
        clipped_at_v1,
    );
    let h0 = clamp(h0_raw, 0.0, box_h);
    let h1 = clamp(h1_raw, 0.0, h0);
    let flat_area = max(0.0, qx1 - q_hi) * box_h;
    let curve_w = max(0.0, q_hi - q_lo);
    var curved_area = 0.0;
    if (curve_w > 0.0) {
        let trap_area = 0.5 * (h0 + h1) * curve_w;
        let du = curve_w / rx;
        let dy = max(0.0, h0 - h1) / ry;
        let s = 0.5 * sqrt(du * du + dy * dy);
        var cap: f32;
        if (s <= 0.25) {
            let s2 = s * s;
            cap = s * s2 * (2.0 / 3.0 + s2 * (0.2 + s2 * (3.0 / 28.0 + s2 * (5.0 / 72.0 + s2 * (35.0 / 704.0)))));
        } else {
            let clamped = min(s, 1.0);
            cap = asin(clamped) - clamped * sqrt(max(0.0, 1.0 - clamped * clamped));
        }
        curved_area = trap_area + rx * ry * cap;
    }
    let inside = clamp(flat_area + curved_area, 0.0, box_area);
    return box_area - inside;
}

fn axis_rrect_area(at: u32, origin: vec2<f32>, domain: vec4<f32>) -> f32 {
    let bounds = outline_bounds(at, origin);
    let clipped = intersect_rects(domain, bounds);
    if (is_empty_rect(clipped)) {
        return 0.0;
    }
    var area = domain_area(clipped);
    let top_radii = frame_floats_at(at + 1u);
    let bottom_radii = frame_floats_at(at + 2u);
    if (top_radii.x > 0.0 && top_radii.y > 0.0) {
        let corner = intersect_rects(
            clipped,
            vec4<f32>(bounds.x, bounds.y, bounds.x + top_radii.x, bounds.y + top_radii.y),
        );
        if (!is_empty_rect(corner)) {
            area -= axis_corner_cut(
                corner.x - bounds.x,
                corner.z - bounds.x,
                corner.y - bounds.y,
                corner.w - bounds.y,
                top_radii.x,
                top_radii.y,
            );
        }
    }
    if (top_radii.z > 0.0 && top_radii.w > 0.0) {
        let corner = intersect_rects(
            clipped,
            vec4<f32>(bounds.z - top_radii.z, bounds.y, bounds.z, bounds.y + top_radii.w),
        );
        if (!is_empty_rect(corner)) {
            area -= axis_corner_cut(
                bounds.z - corner.z,
                bounds.z - corner.x,
                corner.y - bounds.y,
                corner.w - bounds.y,
                top_radii.z,
                top_radii.w,
            );
        }
    }
    if (bottom_radii.x > 0.0 && bottom_radii.y > 0.0) {
        let corner = intersect_rects(
            clipped,
            vec4<f32>(bounds.z - bottom_radii.x, bounds.w - bottom_radii.y, bounds.z, bounds.w),
        );
        if (!is_empty_rect(corner)) {
            area -= axis_corner_cut(
                bounds.z - corner.z,
                bounds.z - corner.x,
                bounds.w - corner.w,
                bounds.w - corner.y,
                bottom_radii.x,
                bottom_radii.y,
            );
        }
    }
    if (bottom_radii.z > 0.0 && bottom_radii.w > 0.0) {
        let corner = intersect_rects(
            clipped,
            vec4<f32>(bounds.x, bounds.w - bottom_radii.w, bounds.x + bottom_radii.z, bounds.w),
        );
        if (!is_empty_rect(corner)) {
            area -= axis_corner_cut(
                corner.x - bounds.x,
                corner.z - bounds.x,
                bounds.w - corner.w,
                bounds.w - corner.y,
                bottom_radii.z,
                bottom_radii.w,
            );
        }
    }
    return max(0.0, area);
}

fn axis_band_area(outer: u32, inner: u32, origin: vec2<f32>, domain: vec4<f32>) -> f32 {
    return max(0.0, axis_rrect_area(outer, origin, domain) - axis_rrect_area(inner, origin, domain));
}

fn axis_cutout_area(caster: u32, origin: vec2<f32>, domain: vec4<f32>) -> f32 {
    return max(0.0, domain_area(domain) - axis_rrect_area(caster, origin, domain));
}
