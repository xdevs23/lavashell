// SPDX-License-Identifier: GPL-3.0-only

fn hard_light(s: f32, d: f32) -> f32 {
    if (s <= 0.5) {
        return 2.0 * s * d;
    }
    return 1.0 - 2.0 * (1.0 - s) * (1.0 - d);
}

fn blend_channel(mode: u32, s: f32, d: f32) -> f32 {
    switch mode {
        case BLEND_OVERLAY: {
            return hard_light(d, s);
        }
        case BLEND_DARKEN: {
            return min(s, d);
        }
        case BLEND_LIGHTEN: {
            return max(s, d);
        }
        case BLEND_COLOR_DODGE: {
            if (d <= 0.0) {
                return 0.0;
            }
            if (s >= 1.0) {
                return 1.0;
            }
            return min(d / (1.0 - s), 1.0);
        }
        case BLEND_COLOR_BURN: {
            if (d >= 1.0) {
                return 1.0;
            }
            if (s <= 0.0) {
                return 0.0;
            }
            return 1.0 - min((1.0 - d) / s, 1.0);
        }
        case BLEND_HARD_LIGHT: {
            return hard_light(s, d);
        }
        case BLEND_SOFT_LIGHT: {
            let dc = max(d, 0.0);
            if (s <= 0.5) {
                return dc - (1.0 - 2.0 * s) * dc * (1.0 - dc);
            }
            var g = sqrt(dc);
            if (dc <= 0.25) {
                g = ((16.0 * dc - 12.0) * dc + 4.0) * dc;
            }
            return dc + (2.0 * s - 1.0) * (g - dc);
        }
        case BLEND_DIFFERENCE: {
            return abs(d - s);
        }
        case BLEND_EXCLUSION: {
            return d + s - 2.0 * d * s;
        }
        default: {
            return s * d;
        }
    }
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(REC2020_LUMA, c);
}

fn saturation(c: vec3<f32>) -> f32 {
    return max(max(c.r, c.g), c.b) - min(min(c.r, c.g), c.b);
}

fn clip_color(c_in: vec3<f32>, l: f32) -> vec3<f32> {
    var c = c_in;
    let lowest = min(min(c.r, c.g), c.b);
    let highest = max(max(c.r, c.g), c.b);
    let upper = max(1.0, l);
    if (lowest < 0.0 && l > lowest) {
        c = vec3<f32>(l) + ((c - vec3<f32>(l)) * l) / (l - lowest);
    }
    if (highest > upper && highest > l) {
        c = vec3<f32>(l) + ((c - vec3<f32>(l)) * (upper - l)) / (highest - l);
    }
    return c;
}

fn set_luminance(c: vec3<f32>, target_luminance: f32) -> vec3<f32> {
    return clip_color(c + vec3<f32>(target_luminance - luminance(c)), target_luminance);
}

fn set_saturation(c: vec3<f32>, s: f32) -> vec3<f32> {
    var low = 0u;
    var middle = 1u;
    var high = 2u;
    if (c[low] > c[middle]) {
        let swapped = low;
        low = middle;
        middle = swapped;
    }
    if (c[middle] > c[high]) {
        let swapped = middle;
        middle = high;
        high = swapped;
    }
    if (c[low] > c[middle]) {
        let swapped = low;
        low = middle;
        middle = swapped;
    }
    var out = vec3<f32>(0.0);
    if (c[high] > c[low]) {
        out[middle] = ((c[middle] - c[low]) * s) / (c[high] - c[low]);
        out[high] = s;
    }
    return out;
}

fn blend_full(mode: u32, src: vec4<f32>, dst: vec4<f32>) -> vec4<f32> {
    let sa = clamp(src.a, 0.0, 1.0);
    let da = clamp(dst.a, 0.0, 1.0);
    switch mode {
        case BLEND_CLEAR: {
            return vec4<f32>(0.0);
        }
        case BLEND_SRC: {
            return src;
        }
        case BLEND_DST: {
            return dst;
        }
        case BLEND_SRC_OVER: {
            return vec4<f32>(src.rgb + dst.rgb * (1.0 - sa), sa + da * (1.0 - sa));
        }
        case BLEND_DST_OVER: {
            return vec4<f32>(src.rgb * (1.0 - da) + dst.rgb, da + sa * (1.0 - da));
        }
        case BLEND_SRC_IN: {
            return vec4<f32>(src.rgb * da, sa * da);
        }
        case BLEND_DST_IN: {
            return vec4<f32>(dst.rgb * sa, da * sa);
        }
        case BLEND_SRC_OUT: {
            return vec4<f32>(src.rgb * (1.0 - da), sa * (1.0 - da));
        }
        case BLEND_DST_OUT: {
            return vec4<f32>(dst.rgb * (1.0 - sa), da * (1.0 - sa));
        }
        case BLEND_SRC_ATOP: {
            return vec4<f32>(src.rgb * da + dst.rgb * (1.0 - sa), da);
        }
        case BLEND_DST_ATOP: {
            return vec4<f32>(src.rgb * (1.0 - da) + dst.rgb * sa, sa);
        }
        case BLEND_XOR: {
            return vec4<f32>(src.rgb * (1.0 - da) + dst.rgb * (1.0 - sa), sa * (1.0 - da) + da * (1.0 - sa));
        }
        case BLEND_PLUS: {
            return vec4<f32>(src.rgb + dst.rgb, min(sa + da, 1.0));
        }
        case BLEND_MODULATE: {
            return vec4<f32>(src.rgb * dst.rgb, sa * da);
        }
        case BLEND_SCREEN: {
            return vec4<f32>(src.rgb + dst.rgb - src.rgb * dst.rgb, sa + da - sa * da);
        }
        default: {}
    }
    let cs = unpremultiplied(src);
    let cd = unpremultiplied(dst);
    var blended: vec3<f32>;
    switch mode {
        case BLEND_HUE: {
            blended = set_luminance(set_saturation(cs, saturation(cd)), luminance(cd));
        }
        case BLEND_SATURATION: {
            blended = set_luminance(set_saturation(cd, saturation(cs)), luminance(cd));
        }
        case BLEND_COLOR: {
            blended = set_luminance(cs, luminance(cd));
        }
        case BLEND_LUMINOSITY: {
            blended = set_luminance(cd, luminance(cs));
        }
        default: {
            blended = vec3<f32>(blend_channel(mode, cs.r, cd.r), blend_channel(mode, cs.g, cd.g), blend_channel(mode, cs.b, cd.b));
        }
    }
    return vec4<f32>(src.rgb * (1.0 - da) + dst.rgb * (1.0 - sa) + sa * da * blended, sa + da * (1.0 - sa));
}
