// SPDX-License-Identifier: GPL-3.0-only
use crate::pointer_icon::SystemPointerIcon;
use lavashell_core::view::Cursor;
use lavashell_core::window::ResizeEdge;

struct Outward {
    right: i8,
    down: i8,
}

fn outward(edge: ResizeEdge) -> Outward {
    let (right, down) = match edge {
        ResizeEdge::Top => (0, -1),
        ResizeEdge::TopRight => (1, -1),
        ResizeEdge::Right => (1, 0),
        ResizeEdge::BottomRight => (1, 1),
        ResizeEdge::Bottom => (0, 1),
        ResizeEdge::BottomLeft => (-1, 1),
        ResizeEdge::Left => (-1, 0),
        ResizeEdge::TopLeft => (-1, -1),
    };
    Outward { right, down }
}

fn double_arrow_along(direction: &Outward) -> SystemPointerIcon {
    match (direction.right, direction.down) {
        (0, _) => SystemPointerIcon::VerticalDoubleArrow,
        (_, 0) => SystemPointerIcon::HorizontalDoubleArrow,
        (right, down) if right == down => SystemPointerIcon::TopLeftDiagonalDoubleArrow,
        _ => SystemPointerIcon::TopRightDiagonalDoubleArrow,
    }
}

#[test]
fn every_resize_edge_shows_the_double_arrow_along_the_direction_the_edge_moves() {
    for edge in ResizeEdge::ALL {
        assert_eq!(
            SystemPointerIcon::from(Cursor::Resize(edge)),
            double_arrow_along(&outward(edge)),
            "{edge:?}"
        );
    }
}

#[test]
fn a_diagonal_double_arrow_is_named_after_the_upper_corner_it_points_to() {
    let top_left_diagonal = [ResizeEdge::TopLeft, ResizeEdge::BottomRight];
    let top_right_diagonal = [ResizeEdge::TopRight, ResizeEdge::BottomLeft];
    for edge in top_left_diagonal {
        assert_eq!(
            SystemPointerIcon::from(Cursor::Resize(edge)),
            SystemPointerIcon::TopLeftDiagonalDoubleArrow,
            "{edge:?}"
        );
    }
    for edge in top_right_diagonal {
        assert_eq!(
            SystemPointerIcon::from(Cursor::Resize(edge)),
            SystemPointerIcon::TopRightDiagonalDoubleArrow,
            "{edge:?}"
        );
    }
}

#[test]
fn opposite_edges_share_one_double_arrow() {
    for edge in ResizeEdge::ALL {
        let Outward { right, down } = outward(edge);
        let opposite = (ResizeEdge::ALL.into_iter())
            .find(|other| {
                let other = outward(*other);
                (other.right, other.down) == (-right, -down)
            })
            .map(|opposite| SystemPointerIcon::from(Cursor::Resize(opposite)));
        assert_eq!(
            opposite,
            Some(SystemPointerIcon::from(Cursor::Resize(edge))),
            "{edge:?}"
        );
    }
}

#[test]
fn the_default_cursor_shows_the_arrow_a_pointer_the_hand_and_text_the_text_icon() {
    assert_eq!(
        SystemPointerIcon::from(Cursor::Default),
        SystemPointerIcon::Arrow
    );
    assert_eq!(
        SystemPointerIcon::from(Cursor::Pointer),
        SystemPointerIcon::Hand
    );
    assert_eq!(
        SystemPointerIcon::from(Cursor::Text),
        SystemPointerIcon::Text
    );
}
