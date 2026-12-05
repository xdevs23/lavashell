// SPDX-License-Identifier: GPL-3.0-only

use crate::brush::Brush;
use crate::effects::{BorderPlacement, Stroke};
use crate::geometry::{Color, Insets, Point, Rect};
use crate::local::Local;
use crate::scene::{DrawCommand, TextStyle};
use crate::shape::Shape;
use crate::units::{Dp, NonNegativeDp};

mod states;

pub(crate) use states::{AnimatedAppearance, ContentColors, Tint};
pub use states::{
    FocusState, HoverState, InteractionAppearance, InteractionState, PointerState, StateStyles,
};

#[derive(Clone, Debug, PartialEq)]
pub struct BorderStyle {
    pub brush: Brush,
    pub width: NonNegativeDp,
    pub radius: Dp,
}

impl BorderStyle {
    pub const NONE: Self = Self {
        brush: Brush::Solid(Color::TRANSPARENT),
        width: NonNegativeDp::ZERO,
        radius: Dp::ZERO,
    };

    pub(crate) fn stroke(&self) -> Stroke {
        Stroke {
            brush: self.brush.clone(),
            width: self.width,
            placement: BorderPlacement::Inside,
        }
    }

    pub(crate) fn stroke_around(&self, rect: Rect) -> DrawCommand {
        DrawCommand::Stroke {
            shape: Shape::rounded(rect, self.radius),
            stroke: self.stroke().translated(Point::new(rect.x, rect.y)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TooltipStyle {
    pub text: TextStyle,
    pub background: Color,
    pub border: BorderStyle,
    pub padding: Insets,
    pub gap: Dp,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InteractionStyle {
    pub states: Option<StateStyles>,
    pub focus: Option<BorderStyle>,
    pub placeholder: Option<Color>,
    pub tooltip: Option<TooltipStyle>,
    pub caret: Option<Color>,
    pub selection: Option<Color>,
}

pub static INTERACTION_STYLE: Local<InteractionStyle> = Local::new(InteractionStyle::default);
