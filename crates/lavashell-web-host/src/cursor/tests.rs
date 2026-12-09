// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn each_cursor_shows_the_css_keyword_of_its_shape() {
    assert_eq!(css_cursor(Cursor::Default), "default");
    assert_eq!(css_cursor(Cursor::Pointer), "pointer");
    assert_eq!(css_cursor(Cursor::Text), "text");
}

#[test]
fn a_resize_cursor_shows_the_double_arrow_along_its_edge() {
    let expected = |edge| match edge {
        ResizeEdge::Left | ResizeEdge::Right => "ew-resize",
        ResizeEdge::Top | ResizeEdge::Bottom => "ns-resize",
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => "nwse-resize",
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => "nesw-resize",
    };
    for edge in ResizeEdge::ALL {
        assert_eq!(css_cursor(Cursor::Resize(edge)), expected(edge), "{edge:?}");
    }
}
