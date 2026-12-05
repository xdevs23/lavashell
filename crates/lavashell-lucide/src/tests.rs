// SPDX-License-Identifier: GPL-3.0-only
use crate::EncodedIcon;
use lavashell_core::prelude::{Dp, Icon, IconPath, Point, Segment, Size};
use std::convert::Infallible;

const fn at(x: f64, y: f64) -> Point {
    Point::new(Dp::new(x), Dp::new(y))
}

static TRIANGLE: EncodedIcon = EncodedIcon(Icon {
    grid: Size::new(Dp::new(24.0), Dp::new(16.0)),
    paths: &[IconPath {
        start: at(1.0, 2.0),
        segments: &[Segment::Line(at(3.0, 4.0)), Segment::Line(at(5.0, 2.0))],
        closed: true,
        stroke: Some(2.0),
    }],
});

#[test]
fn an_encoded_icon_gives_the_geometry_it_holds() -> Result<(), Infallible> {
    assert!(std::ptr::eq(TRIANGLE.icon()?, &raw const TRIANGLE.0));
    assert_eq!(
        TRIANGLE.icon()?.grid,
        Size::new(Dp::new(24.0), Dp::new(16.0))
    );
    Ok(())
}

#[test]
fn the_build_converts_the_lucide_files() -> Result<(), Infallible> {
    assert_ne!(crate::SEARCH.icon()?.paths, []);
    assert!(
        crate::HEART
            .icon()?
            .paths
            .first()
            .is_some_and(|path| path.closed)
    );
    Ok(())
}
