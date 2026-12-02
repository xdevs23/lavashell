// SPDX-License-Identifier: GPL-3.0-only
use crate::test_error::TestError;
use crate::text::Shaper;
use lavashell_core::prelude::*;
use lavashell_core::scene::tree::{Change, Content, Node, Packet, SceneNodeId, SceneTree};
use lavashell_core::surface::SurfaceId;
use lavashell_core::view::frame_into;
use lavashell_test_fixtures::{WithoutFailures, show_all};
use std::time::Duration;

pub const TEST_SURFACE: SurfaceId = SurfaceId::numbered(0);
pub const CARD: Color = Color::rgb(0x002a_4d8f);
pub const LIGHT: Color = Color::rgb(0x00fe_ddaa);

#[must_use]
pub fn card_and_light_halves() -> Vec<DrawCommand> {
    let half = |x: f64, color: Color| DrawCommand::Fill {
        shape: Rect::new(Dp::new(x), Dp::ZERO, 20.dp(), 30.dp()).into(),
        brush: color.into(),
    };
    vec![half(0.0, CARD), half(20.0, LIGHT)]
}

#[must_use]
pub fn pane(effect: Backdrop) -> DrawCommand {
    DrawCommand::Backdrop {
        shape: lavashell_core::shape::RoundedRect::new(
            Rect::new(4.dp(), 4.dp(), 32.dp(), 22.dp()),
            lavashell_core::shape::Corners::all(6.dp()),
        )
        .into(),
        effect,
    }
}
pub const BACKGROUND_STRIPE_COLORS: [Color; 2] = [Color::rgb(0x0011_2255), Color::rgb(0x00fe_ddaa)];

pub fn insert(id: u64, parent: Option<u64>, index: usize, node: Node) -> Change {
    Change::Insert {
        id: SceneNodeId(id),
        parent: parent.map(SceneNodeId),
        index,
        node,
    }
}

pub fn leaves(packets: impl IntoIterator<Item = Packet>) -> Result<SceneSnapshot, TestError> {
    let changes = (1_u64..)
        .zip(packets.into_iter().enumerate())
        .map(|(id, (index, packet))| insert(id, None, index, Node::Leaf(Content::Packet(packet))));
    let mut tree = SceneTree::default();
    show_all(&mut tree, changes)?;
    Ok(tree.snapshot())
}

#[must_use]
pub fn commands(scene: &SceneSnapshot) -> Vec<DrawCommand> {
    scene.at(Duration::ZERO).leaf_commands().cloned().collect()
}

pub fn framed_commands(
    view: &mut View,
    viewport: Viewport,
    shaper: &mut Shaper,
) -> Result<Vec<DrawCommand>, TestError> {
    let mut builder = SceneBuilder::default();
    (frame_into(
        view,
        viewport,
        &mut shaper.surface(TEST_SURFACE),
        &mut builder,
    ))
    .without_failures()?;
    Ok(commands(&builder.snapshot()))
}
