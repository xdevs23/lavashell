// SPDX-License-Identifier: GPL-3.0-only
use crate::outline::{Converted, Outline, Segment};
use kurbo::Point;
use proc_macro2::{Ident, Literal, TokenStream};
use quote::quote;

pub fn quote_icons(icons: &[(Ident, Converted)]) -> TokenStream {
    let statics = icons.iter().map(|(name, icon)| {
        let icon = quote_icon(icon);
        quote! { pub static #name: crate::EncodedIcon = crate::EncodedIcon(#icon); }
    });
    quote! {
        use ::lavashell_core::prelude::{Dp, Icon, IconPath, Point, Segment, Size};

        const fn dp(bits: u64) -> Dp {
            Dp::new(f64::from_bits(bits))
        }

        const fn at(x: u64, y: u64) -> Point {
            Point::new(dp(x), dp(y))
        }

        #(#statics)*
    }
}

fn quote_icon(Converted { grid, paths }: &Converted) -> TokenStream {
    let (width, height) = (number(grid.width), number(grid.height));
    let paths = paths.iter().map(quote_path);
    quote! {
        Icon {
            grid: Size::new(dp(#width), dp(#height)),
            paths: &[#(#paths),*],
        }
    }
}

fn quote_path(outline: &Outline) -> TokenStream {
    let start = quote_point(outline.start);
    let segments = outline.segments.iter().copied().map(quote_segment);
    let closed = outline.closed;
    let stroke = outline.stroke.map_or_else(
        || quote! { None },
        |width| {
            let width = number(width);
            quote! { Some(f64::from_bits(#width)) }
        },
    );
    quote! {
        IconPath {
            start: #start,
            segments: &[#(#segments),*],
            closed: #closed,
            stroke: #stroke,
        }
    }
}

fn quote_segment(segment: Segment) -> TokenStream {
    match segment {
        Segment::Line(to) => {
            let to = quote_point(to);
            quote! { Segment::Line(#to) }
        }
        Segment::Quadratic { control, to } => {
            let (control, to) = (quote_point(control), quote_point(to));
            quote! { Segment::Quadratic { control: #control, to: #to } }
        }
        Segment::Cubic {
            first_control,
            second_control,
            to,
        } => {
            let (first_control, second_control) =
                (quote_point(first_control), quote_point(second_control));
            let to = quote_point(to);
            quote! {
                Segment::Cubic {
                    first_control: #first_control,
                    second_control: #second_control,
                    to: #to,
                }
            }
        }
    }
}

fn quote_point(point: Point) -> TokenStream {
    let (x, y) = (number(point.x), number(point.y));
    quote! { at(#x, #y) }
}

fn number(value: f64) -> Literal {
    Literal::u64_unsuffixed(value.to_bits())
}

#[cfg(test)]
mod tests;
