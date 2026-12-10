// SPDX-License-Identifier: GPL-3.0-only
use crate::color::{REC2020_LUMA, WorkingPixel};
use lavashell_enum_values::enum_with_values;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum BlendMode {
        Clear,
        Src,
        Dst,
        SrcOver,
        DstOver,
        SrcIn,
        DstIn,
        SrcOut,
        DstOut,
        SrcAtop,
        DstAtop,
        Xor,
        Plus,
        Modulate,
        Screen,
        Overlay,
        Darken,
        Lighten,
        ColorDodge,
        ColorBurn,
        HardLight,
        SoftLight,
        Difference,
        Exclusion,
        Multiply,
        Hue,
        Saturation,
        Color,
        Luminosity,
    }

    pub const ALL;
}

#[derive(Clone, Copy)]
enum ComponentMode {
    Separable(fn(f64, f64) -> f64),
    NonSeparable(fn([f64; 3], [f64; 3]) -> [f64; 3]),
}

impl BlendMode {
    #[must_use]
    pub const fn is_linear_srgb_target_invariant(self) -> bool {
        matches!(
            self,
            Self::Clear
                | Self::Src
                | Self::Dst
                | Self::SrcOver
                | Self::DstOver
                | Self::SrcIn
                | Self::DstIn
                | Self::SrcOut
                | Self::DstOut
                | Self::SrcAtop
                | Self::DstAtop
                | Self::Xor
        )
    }

    #[must_use]
    pub const fn coverage_folds_into_source(self) -> bool {
        matches!(
            self,
            Self::Dst
                | Self::SrcOver
                | Self::DstOver
                | Self::DstOut
                | Self::SrcAtop
                | Self::Xor
                | Self::Screen
        )
    }

    #[must_use]
    pub const fn changes_destination_under_transparent_source(self) -> bool {
        matches!(
            self,
            Self::Clear
                | Self::Src
                | Self::SrcIn
                | Self::DstIn
                | Self::SrcOut
                | Self::DstAtop
                | Self::Modulate
        )
    }

    #[must_use]
    pub fn apply(self, src: WorkingPixel, dst: WorkingPixel, coverage: f64) -> WorkingPixel {
        let coverage = coverage.clamp(0.0, 1.0);
        if coverage <= 0.0 {
            dst
        } else if coverage >= 1.0 {
            self.apply_full(src, dst)
        } else {
            dst.lerp(self.apply_full(src, dst), coverage)
        }
    }

    #[must_use]
    pub fn apply_full(self, src: WorkingPixel, dst: WorkingPixel) -> WorkingPixel {
        let sa = src.alpha().clamp(0.0, 1.0);
        let da = dst.alpha().clamp(0.0, 1.0);
        let [source_color, destination_color] = [src, dst].map(WorkingPixel::color_channels);
        let with_alpha = |[red, green, blue]: [f64; 3], alpha: f64| {
            WorkingPixel::from_channels([red, green, blue, alpha])
        };
        let per_channel = |channel: fn(f64, f64) -> f64, alpha: f64| {
            with_alpha(
                std::array::from_fn(|index| channel(source_color[index], destination_color[index])),
                alpha,
            )
        };
        let porter_duff = |source: f64, destination: f64, alpha: f64| {
            let color = std::array::from_fn(|index| {
                source_color[index] * source + destination_color[index] * destination
            });
            with_alpha(color, alpha)
        };
        match self {
            Self::Clear => WorkingPixel::TRANSPARENT,
            Self::Src => src,
            Self::Dst => dst,
            Self::SrcOver => porter_duff(1.0, 1.0 - sa, sa + da * (1.0 - sa)),
            Self::DstOver => porter_duff(1.0 - da, 1.0, da + sa * (1.0 - da)),
            Self::SrcIn => porter_duff(da, 0.0, sa * da),
            Self::DstIn => porter_duff(0.0, sa, da * sa),
            Self::SrcOut => porter_duff(1.0 - da, 0.0, sa * (1.0 - da)),
            Self::DstOut => porter_duff(0.0, 1.0 - sa, da * (1.0 - sa)),
            Self::SrcAtop => porter_duff(da, 1.0 - sa, da),
            Self::DstAtop => porter_duff(1.0 - da, sa, sa),
            Self::Xor => porter_duff(1.0 - da, 1.0 - sa, sa * (1.0 - da) + da * (1.0 - sa)),
            Self::Plus => per_channel(|s, d| s + d, (sa + da).min(1.0)),
            Self::Modulate => per_channel(|s, d| s * d, sa * da),
            Self::Screen => per_channel(|s, d| s + d - s * d, sa + da - sa * da),
            Self::Overlay => blend_components(ComponentMode::Separable(overlay), src, dst),
            Self::Darken => blend_components(ComponentMode::Separable(f64::min), src, dst),
            Self::Lighten => blend_components(ComponentMode::Separable(f64::max), src, dst),
            Self::ColorDodge => blend_components(ComponentMode::Separable(color_dodge), src, dst),
            Self::ColorBurn => blend_components(ComponentMode::Separable(color_burn), src, dst),
            Self::HardLight => blend_components(ComponentMode::Separable(hard_light), src, dst),
            Self::SoftLight => blend_components(ComponentMode::Separable(soft_light), src, dst),
            Self::Difference => {
                blend_components(ComponentMode::Separable(|s, d| (d - s).abs()), src, dst)
            }
            Self::Exclusion => blend_components(
                ComponentMode::Separable(|s, d| d + s - 2.0 * d * s),
                src,
                dst,
            ),
            Self::Multiply => blend_components(ComponentMode::Separable(|s, d| s * d), src, dst),
            Self::Hue => blend_components(
                ComponentMode::NonSeparable(|s, d| set_lum(set_sat(s, sat(d)), lum(d))),
                src,
                dst,
            ),
            Self::Saturation => blend_components(
                ComponentMode::NonSeparable(|s, d| set_lum(set_sat(d, sat(s)), lum(d))),
                src,
                dst,
            ),
            Self::Color => blend_components(
                ComponentMode::NonSeparable(|s, d| set_lum(s, lum(d))),
                src,
                dst,
            ),
            Self::Luminosity => blend_components(
                ComponentMode::NonSeparable(|s, d| set_lum(d, lum(s))),
                src,
                dst,
            ),
        }
    }
}

fn blend_components(mode: ComponentMode, src: WorkingPixel, dst: WorkingPixel) -> WorkingPixel {
    let sa = src.alpha().clamp(0.0, 1.0);
    let da = dst.alpha().clamp(0.0, 1.0);
    let (cs, cd) = (src.unpremultiplied(), dst.unpremultiplied());
    let blended = match mode {
        ComponentMode::Separable(channel) => {
            std::array::from_fn(|index| channel(cs[index], cd[index]))
        }
        ComponentMode::NonSeparable(colors) => colors(cs, cd),
    };
    let [s, d] = [src, dst].map(WorkingPixel::color_channels);
    let mix =
        |index: usize| s[index] * (1.0 - da) + d[index] * (1.0 - sa) + sa * da * blended[index];
    WorkingPixel::from_channels([mix(0), mix(1), mix(2), sa + da * (1.0 - sa)])
}

fn hard_light(s: f64, d: f64) -> f64 {
    if s <= 0.5 {
        2.0 * s * d
    } else {
        1.0 - 2.0 * (1.0 - s) * (1.0 - d)
    }
}

fn overlay(s: f64, d: f64) -> f64 {
    hard_light(d, s)
}

fn color_dodge(s: f64, d: f64) -> f64 {
    if d <= 0.0 {
        0.0
    } else if s >= 1.0 {
        1.0
    } else {
        (d / (1.0 - s)).min(1.0)
    }
}

fn color_burn(s: f64, d: f64) -> f64 {
    if d >= 1.0 {
        1.0
    } else if s <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - d) / s).min(1.0)
    }
}

fn soft_light(s: f64, d: f64) -> f64 {
    let d = d.max(0.0);
    if s <= 0.5 {
        d - (1.0 - 2.0 * s) * d * (1.0 - d)
    } else {
        let g = if d <= 0.25 {
            ((16.0 * d - 12.0) * d + 4.0) * d
        } else {
            libm::sqrt(d)
        };
        d + (2.0 * s - 1.0) * (g - d)
    }
}

fn lum(c: [f64; 3]) -> f64 {
    REC2020_LUMA[0] * c[0] + REC2020_LUMA[1] * c[1] + REC2020_LUMA[2] * c[2]
}

fn sat(c: [f64; 3]) -> f64 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_lum(c: [f64; 3], target: f64) -> [f64; 3] {
    let shift = target - lum(c);
    clip_color(c.map(|channel| channel + shift), target)
}

fn clip_color(mut c: [f64; 3], l: f64) -> [f64; 3] {
    let lowest = c[0].min(c[1]).min(c[2]);
    let highest = c[0].max(c[1]).max(c[2]);
    let upper = 1.0_f64.max(l);
    if lowest < 0.0 && l > lowest {
        for channel in &mut c {
            *channel = l + ((*channel - l) * l) / (l - lowest);
        }
    }
    if highest > upper && highest > l {
        for channel in &mut c {
            *channel = l + ((*channel - l) * (upper - l)) / (highest - l);
        }
    }
    c
}

fn set_sat(c: [f64; 3], s: f64) -> [f64; 3] {
    let mut order = [0_usize, 1, 2];
    order.sort_by(|&a, &b| c[a].total_cmp(&c[b]));
    let [low, middle, high] = order;
    let mut out = [0.0; 3];
    if c[high] > c[low] {
        out[middle] = ((c[middle] - c[low]) * s) / (c[high] - c[low]);
        out[high] = s;
    }
    out
}
