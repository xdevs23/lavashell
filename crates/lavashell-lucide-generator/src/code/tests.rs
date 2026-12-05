// SPDX-License-Identifier: GPL-3.0-only
use super::quote_icons;
use crate::outline::{Converted, GridSize, Outline, Segment};
use kurbo::Point;
use proc_macro2::{Ident, Literal, Span};
use quote::quote;

fn bits(value: f64) -> Literal {
    Literal::u64_unsuffixed(value.to_bits())
}

#[test]
fn an_icon_becomes_a_static_that_holds_the_exact_bits_of_its_geometry() {
    let rounded = 0.1 + 0.2;
    let icon = Converted {
        grid: GridSize {
            width: 24.0,
            height: 16.0,
        },
        paths: vec![
            Outline {
                start: Point::new(1.0, rounded),
                segments: vec![
                    Segment::Line(Point::new(3.0, 4.0)),
                    Segment::Quadratic {
                        control: Point::new(5.0, 6.0),
                        to: Point::new(7.0, 8.0),
                    },
                    Segment::Cubic {
                        first_control: Point::new(9.0, 10.0),
                        second_control: Point::new(11.0, 12.0),
                        to: Point::new(-13.0, 14.0),
                    },
                ],
                closed: true,
                stroke: Some(2.0),
            },
            Outline {
                start: Point::new(0.5, 0.5),
                segments: vec![Segment::Line(Point::new(1.5, 0.5))],
                closed: false,
                stroke: None,
            },
        ],
    };
    let [w, h] = [24.0, 16.0].map(bits);
    let [one, rounded, three, four, five, six, seven, eight] =
        [1.0, rounded, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0].map(bits);
    let [nine, ten, eleven, twelve, minus_thirteen, fourteen, two] =
        [9.0, 10.0, 11.0, 12.0, -13.0, 14.0, 2.0].map(bits);
    let [half, one_and_half] = [0.5, 1.5].map(bits);
    let expected = quote! {
        use ::lavashell_core::prelude::{Dp, Icon, IconPath, Point, Segment, Size};

        const fn dp(bits: u64) -> Dp {
            Dp::new(f64::from_bits(bits))
        }

        const fn at(x: u64, y: u64) -> Point {
            Point::new(dp(x), dp(y))
        }

        pub static TRIANGLE: crate::EncodedIcon = crate::EncodedIcon(Icon {
            grid: Size::new(dp(#w), dp(#h)),
            paths: &[
                IconPath {
                    start: at(#one, #rounded),
                    segments: &[
                        Segment::Line(at(#three, #four)),
                        Segment::Quadratic { control: at(#five, #six), to: at(#seven, #eight) },
                        Segment::Cubic {
                            first_control: at(#nine, #ten),
                            second_control: at(#eleven, #twelve),
                            to: at(#minus_thirteen, #fourteen),
                        }
                    ],
                    closed: true,
                    stroke: Some(f64::from_bits(#two)),
                },
                IconPath {
                    start: at(#half, #half),
                    segments: &[Segment::Line(at(#one_and_half, #half))],
                    closed: false,
                    stroke: None,
                }
            ],
        });
    };
    let name = Ident::new("TRIANGLE", Span::call_site());
    assert_eq!(
        quote_icons(&[(name, icon)]).to_string(),
        expected.to_string()
    );
}
