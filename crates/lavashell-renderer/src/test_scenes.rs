// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::prelude::*;
use lavashell_core::surface::SurfaceId;
use lavashell_ids::IdsExhausted;
use lavashell_test_fixtures::issued_surface_id;
use std::time::Duration;

pub fn test_surface() -> Result<SurfaceId, IdsExhausted> {
    issued_surface_id(0)
}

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
#[must_use]
pub fn commands(scene: &SceneSnapshot) -> Vec<DrawCommand> {
    scene.at(Duration::ZERO).leaf_commands().cloned().collect()
}
