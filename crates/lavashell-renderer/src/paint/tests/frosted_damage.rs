// SPDX-License-Identifier: GPL-3.0-only
use super::{Screen, drawn_commands, fill};
use crate::test_error::TestError;
use lavashell_core::prelude::*;
use lavashell_core::scene::tree::{
    Change, Content, GroupValues, Node, Packet, SceneNodeId, SceneTree, Slot, SlotChange,
};
use lavashell_draw::PixelRect;
use lavashell_test_fixtures::insert;
use lavashell_test_fixtures::show_all;
use std::sync::Arc;
use std::time::Duration;

const WIDTH: u32 = 240;

const HEIGHT: u32 = 120;

const WALLPAPER: u64 = 1;

const CARET: u64 = 2;

const SQUARE: u64 = 3;

const FROST: u64 = 4;

const FADE: u64 = 5;

const PANEL: u64 = 6;

const SQUARE_ORIGIN_AND_SIZE: [f64; 4] = [100.0, 50.0, 20.0, 20.0];

fn screen() -> Result<Screen, TestError> {
    Screen::new(WIDTH, HEIGHT, Affine::IDENTITY)
}

fn packet(commands: Vec<DrawCommand>) -> Result<Content, TestError> {
    Ok(Content::Packet(Packet::new(Arc::from(commands))?))
}

fn stripes(d: &mut Drawing<'_>, size: Size) {
    let colors = [0x00e6_4632, 0x003c_c878, 0x0032_5ae6, 0x00f0_d23c].map(Color::rgb);
    for (stripe, color) in (0_u32..).zip(colors) {
        let left = Dp::new(f64::from(stripe * 60));
        d.fill(Rect::new(left, 0.dp(), 60.dp(), size.height), color);
    }
}

fn frosted_wallpaper(size: Size) -> Result<Node, TestError> {
    let frost = Backdrop::blur(3.dp())?;
    let commands = drawn_commands(size, move |d| {
        stripes(d, size);
        d.backdrop(Rect::from_size(size), frost);
    })?;
    Ok(Node::Leaf(packet(commands)?))
}

fn caret(left: f64) -> Result<Content, TestError> {
    packet(vec![fill(
        Rect::new(Dp::new(left), 52.dp(), 2.dp(), 16.dp()),
        Color::WHITE,
    )])
}

fn square(color: u32) -> Result<Content, TestError> {
    let [x, y, width, height] = SQUARE_ORIGIN_AND_SIZE.map(Dp::new);
    packet(vec![fill(
        Rect::new(x, y, width, height),
        Color::rgb(color),
    )])
}

struct Repainted {
    redrawn: Option<PixelRect>,
    counted: u64,
}

fn repaint_each(steps: Vec<Vec<Change>>) -> Result<Vec<Repainted>, TestError> {
    let mut shown = screen()?;
    let viewport = Viewport::new(shown.size(), Density::ONE);
    let mut tree = SceneTree::default();
    let mut tracker = DamageTracker::default();
    let mut repainted = Vec::new();
    for (at, changes) in steps.into_iter().enumerate() {
        show_all(&mut tree, changes)?;
        let damage = tracker.damage(tree.snapshot().at(Duration::ZERO), viewport);
        let counted_before = shown.painter.render_stats().damaged_pixels;
        shown.paint(&tree, damage)?;
        let mut fresh = screen()?;
        fresh.paint_all(&tree)?;
        assert!(shown.pixels() == fresh.pixels(), "frame {at}");
        repainted.push(Repainted {
            redrawn: shown.plan.scissor(),
            counted: shown.painter.render_stats().damaged_pixels - counted_before,
        });
    }
    Ok(repainted)
}

fn pixels_within(redrawn: Option<PixelRect>) -> Result<u64, TestError> {
    let pixels = (0..HEIGHT).flat_map(|y| (0..WIDTH).map(move |x| PixelRect::pixel(x, y)));
    let within = pixels
        .filter(|&pixel| redrawn.is_some_and(|redrawn| redrawn.overlaps(pixel)))
        .count();
    Ok(u64::try_from(within)?)
}

#[test]
fn a_caret_over_a_frosted_screen_repaints_like_a_fresh_frame_inside_a_small_region()
-> Result<(), TestError> {
    let size = screen()?.size();
    let repainted = repaint_each(vec![
        vec![
            insert(WALLPAPER, None, 0, frosted_wallpaper(size)?),
            insert(CARET, None, 1, Node::Leaf(caret(110.0)?)),
        ],
        vec![Change::SetContent {
            id: SceneNodeId(CARET),
            content: caret(130.0)?,
        }],
        vec![Change::Remove {
            id: SceneNodeId(CARET),
        }],
        vec![insert(CARET, None, 1, Node::Leaf(caret(110.0)?))],
    ])?;
    for (at, frame) in repainted.iter().enumerate().skip(1) {
        let redrawn =
            (frame.redrawn).ok_or(TestError::Unexpected("a caret frame that redraws nothing"))?;
        let surface = f64::from(WIDTH * HEIGHT);
        assert!(
            redrawn.width() * redrawn.height() < surface / 4.0,
            "frame {at}: {redrawn:?}"
        );
    }
    Ok(())
}

#[test]
fn a_change_under_a_frosted_backdrop_repaints_like_a_fresh_frame_and_counts_the_pixels_redrawn()
-> Result<(), TestError> {
    let size = screen()?.size();
    let frost = Backdrop::blur(3.dp())?;
    let frosted = drawn_commands(size, move |d| d.backdrop(Rect::from_size(size), frost))?;
    let repainted = repaint_each(vec![
        vec![
            insert(
                WALLPAPER,
                None,
                0,
                Node::Leaf(packet(drawn_commands(size, move |d| stripes(d, size))?)?),
            ),
            insert(SQUARE, None, 1, Node::Leaf(square(0x00ff_ffff)?)),
            insert(FROST, None, 2, Node::Leaf(packet(frosted)?)),
        ],
        vec![Change::SetContent {
            id: SceneNodeId(SQUARE),
            content: square(0x0010_1010)?,
        }],
    ])?;
    let [_first, changed] = repainted.as_slice() else {
        return Err(TestError::Unexpected("a frame count other than two"));
    };
    let redrawn = (changed.redrawn).ok_or(TestError::Unexpected(
        "a changed square that redraws nothing",
    ))?;
    let [x, y, width, height] = SQUARE_ORIGIN_AND_SIZE;
    let square = PixelRect::from_origin_size(x, y, width, height)?;
    assert_eq!(redrawn.union(square), redrawn);
    assert!(redrawn.width() > square.width() && redrawn.height() > square.height());
    assert_eq!(changed.counted, pixels_within(changed.redrawn)?);
    Ok(())
}

#[test]
fn a_frosted_panel_faded_from_half_to_nothing_and_back_repaints_like_a_fresh_frame()
-> Result<(), TestError> {
    let size = screen()?.size();
    let frost = Backdrop::blur(3.dp())?;
    let panel = Rect::new(80.dp(), 30.dp(), 60.dp(), 50.dp());
    let faded_panel = drawn_commands(size, move |d| {
        d.backdrop(panel, frost);
        d.fill(panel, Color::rgba(0x00f0_f0f0, 0x60));
    })?;
    let opacity = |opacity: f64| Change::SetSlot {
        id: SceneNodeId(FADE),
        slot: SlotChange::Opacity(Slot::Value(opacity)),
    };
    let half = GroupValues {
        opacity: 0.5,
        ..GroupValues::default()
    };
    let repainted = repaint_each(vec![
        vec![
            insert(
                WALLPAPER,
                None,
                0,
                Node::Leaf(packet(drawn_commands(size, move |d| stripes(d, size))?)?),
            ),
            insert(FADE, None, 1, Node::Group(half.into())),
            insert(PANEL, Some(FADE), 0, Node::Leaf(packet(faded_panel)?)),
        ],
        vec![opacity(0.0)],
        vec![opacity(0.5)],
    ])?;
    for (at, frame) in repainted.iter().enumerate().skip(1) {
        let redrawn =
            (frame.redrawn).ok_or(TestError::Unexpected("a fade that redraws nothing"))?;
        assert!(
            redrawn.width() < f64::from(WIDTH),
            "frame {at}: {redrawn:?}"
        );
        assert_eq!(frame.counted, pixels_within(frame.redrawn)?, "frame {at}");
    }
    Ok(())
}
