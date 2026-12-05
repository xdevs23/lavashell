// SPDX-License-Identifier: GPL-3.0-only
use super::BorderStyle;
use crate::animation::{Composite, Fading, MotionSpec, composite_fields};
use crate::color::{ColorIn, ColorInterpolation};
use crate::effects::{Interpolated, Material, ShapedMaterial, Stroke};
use crate::geometry::Color;
use crate::shape::Corners;
use crate::units::{Dp, Fraction, ScaleFactor};
use std::{fmt, rc::Rc};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InteractionState {
    pub pointer: PointerState,
    pub focus: FocusState,
    pub disabled: bool,
    pub selected: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerState {
    pub hover: HoverState,
    pub active: bool,
    pub captured: bool,
}

impl PointerState {
    #[must_use]
    pub fn is_hovered(&self) -> bool {
        self.hover == HoverState::OverNode
    }

    #[must_use]
    pub fn is_hovered_within(&self) -> bool {
        self.hover != HoverState::Elsewhere
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HoverState {
    #[default]
    Elsewhere,
    OverDescendant,
    OverNode,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FocusState {
    pub focused: bool,
    pub visible: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InteractionAppearance {
    tint: Option<(Color, Corners)>,
    overlay: Option<(Color, Corners)>,
    outline: BorderStyle,
    material: Option<ShapedMaterial>,
    content: Option<Color>,
    scale: ScaleFactor,
    opacity: Fraction,
}

impl Default for InteractionAppearance {
    fn default() -> Self {
        Self {
            tint: None,
            overlay: None,
            outline: BorderStyle::NONE,
            material: None,
            content: None,
            scale: ScaleFactor::ONE,
            opacity: crate::constant!(Fraction::try_new(1.0)),
        }
    }
}

impl InteractionAppearance {
    #[must_use]
    pub fn tint(mut self, color: Color, corners: impl Into<Corners>) -> Self {
        self.tint = Some((color, corners.into()));
        self
    }

    #[must_use]
    pub fn overlay(mut self, color: Color, corners: impl Into<Corners>) -> Self {
        self.overlay = Some((color, corners.into()));
        self
    }

    #[must_use]
    pub fn outline(mut self, outline: BorderStyle) -> Self {
        self.outline = outline;
        self
    }

    #[must_use]
    pub fn material(mut self, material: Material, corners: impl Into<Corners>) -> Self {
        self.material = Some(ShapedMaterial::new(material, corners));
        self
    }

    #[must_use]
    pub fn content(mut self, color: Color) -> Self {
        self.content = Some(color);
        self
    }

    #[must_use]
    pub fn scale(mut self, scale: ScaleFactor) -> Self {
        self.scale = scale;
        self
    }

    #[must_use]
    pub fn opacity(mut self, opacity: Fraction) -> Self {
        self.opacity = opacity;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ContentColor {
    color: ColorIn,
    weight: f64,
}

impl ContentColor {
    pub fn applied_to(&self, color: Color) -> Color {
        let ColorIn {
            color: content,
            interpolation,
        } = self.color;
        color.mix_in(content, self.weight, interpolation)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ContentColors(Vec<ContentColor>);

impl ContentColors {
    pub const NONE: Self = Self(Vec::new());

    pub fn pushed(&self, content: ContentColor) -> Self {
        let mut colors = self.0.clone();
        colors.push(content);
        Self(colors)
    }

    pub fn applied_to(&self, color: Color) -> Color {
        (self.0.iter()).fold(color, |color, content| content.applied_to(color))
    }
}

impl Composite for ContentColor {
    type Parts = (ColorIn, f64);

    fn parts(&self) -> (ColorIn, f64) {
        (self.color, self.weight)
    }

    fn with_parts(&self, (color, weight): (ColorIn, f64)) -> Self {
        Self { color, weight }
    }
}

impl Fading for ContentColor {
    fn faded(&self) -> Self {
        Self {
            weight: 0.0,
            ..*self
        }
    }
}

composite_fields! {
    pub(crate) struct Tint {
        pub color: ColorIn,
        pub corners: Corners,
    }
}

impl Tint {
    fn new((color, corners): (Color, Corners), interpolation: ColorInterpolation) -> Self {
        Self {
            color: color.interpolated(interpolation),
            corners,
        }
    }

    fn with_nonnegative_corners(self) -> Self {
        Self {
            corners: self.corners.map(|radius| radius.max(Dp::ZERO)),
            ..self
        }
    }
}

impl Fading for Tint {
    fn faded(&self) -> Self {
        Self {
            color: ColorIn {
                color: self.color.color.with_alpha(0.0),
                ..self.color
            },
            corners: self.corners,
        }
    }
}

composite_fields! {
    pub(crate) struct Outline {
        pub stroke: Interpolated<Stroke>,
        pub radius: Dp,
    }
}

impl Fading for Outline {
    fn faded(&self) -> Self {
        Self {
            stroke: self.stroke.faded(),
            radius: self.radius,
        }
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct AnimatedAppearance {
    pub tint: Option<Tint>,
    pub overlay: Option<Tint>,
    pub outline: Option<Outline>,
    pub material: Option<Interpolated<ShapedMaterial>>,
    pub content: Option<ContentColor>,
    pub scale: ScaleFactor,
    pub opacity: Fraction,
}

composite_fields! {
    pub(crate) struct AnimatedAppearanceParts {
        tint: Option<Tint>,
        overlay: Option<Tint>,
        outline: Option<Outline>,
        material: Option<Interpolated<ShapedMaterial>>,
        content: Option<ContentColor>,
        scale: ScaleFactor,
        opacity: Fraction,
    }
}

impl Composite for AnimatedAppearance {
    type Parts = AnimatedAppearanceParts;

    fn parts(&self) -> AnimatedAppearanceParts {
        AnimatedAppearanceParts {
            tint: self.tint.clone(),
            overlay: self.overlay.clone(),
            outline: self.outline.clone(),
            material: self.material.clone(),
            content: self.content,
            scale: self.scale,
            opacity: self.opacity,
        }
    }

    fn with_parts(&self, parts: AnimatedAppearanceParts) -> Self {
        let outline = parts.outline.map(|outline| Outline {
            radius: outline.radius.max(Dp::ZERO),
            ..outline
        });
        Self {
            tint: parts.tint.map(Tint::with_nonnegative_corners),
            overlay: parts.overlay.map(Tint::with_nonnegative_corners),
            outline,
            material: parts.material,
            content: parts.content,
            scale: parts.scale,
            opacity: parts.opacity,
        }
    }
}

impl AnimatedAppearance {
    pub(crate) fn reach(&self, channel_step: f64) -> Dp {
        let outline = (self.outline.iter()).map(|outline| outline.stroke.value().reach());
        let material =
            (self.material.iter()).map(|material| material.value().material.reach(channel_step));
        outline.chain(material).fold(Dp::ZERO, Dp::max)
    }

    fn new(appearance: InteractionAppearance, interpolation: ColorInterpolation) -> Self {
        let InteractionAppearance {
            tint,
            overlay,
            outline,
            material,
            content,
            scale,
            opacity,
        } = appearance;
        let stroke = outline.stroke();
        Self {
            tint: tint.map(|tint| Tint::new(tint, interpolation)),
            overlay: overlay.map(|overlay| Tint::new(overlay, interpolation)),
            outline: stroke.paints().then(|| Outline {
                stroke: Interpolated::new(stroke, interpolation),
                radius: outline.radius,
            }),
            material: material.map(|material| Interpolated::new(material, interpolation)),
            content: content.map(|color| ContentColor {
                color: color.interpolated(interpolation),
                weight: 1.0,
            }),
            scale,
            opacity,
        }
    }
}

#[derive(Clone)]
pub struct StateStyles {
    resolve: Rc<dyn Fn(InteractionState) -> InteractionAppearance>,
    pub(crate) motion: MotionSpec,
    color_interpolation: ColorInterpolation,
}

impl StateStyles {
    pub fn new(resolve: impl Fn(InteractionState) -> InteractionAppearance + 'static) -> Self {
        Self {
            resolve: Rc::new(resolve),
            motion: MotionSpec::Instant,
            color_interpolation: ColorInterpolation::default(),
        }
    }

    #[must_use]
    pub fn motion(mut self, motion: impl Into<MotionSpec>) -> Self {
        self.motion = motion.into();
        self
    }

    #[must_use]
    pub fn color_interpolation(mut self, interpolation: ColorInterpolation) -> Self {
        self.color_interpolation = interpolation;
        self
    }

    pub(crate) fn appearance(&self, state: InteractionState) -> AnimatedAppearance {
        AnimatedAppearance::new((self.resolve)(state), self.color_interpolation)
    }
}

impl fmt::Debug for StateStyles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StateStyles")
            .field("motion", &self.motion)
            .field("color_interpolation", &self.color_interpolation)
            .finish_non_exhaustive()
    }
}

impl PartialEq for StateStyles {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.resolve, &other.resolve)
            && self.motion == other.motion
            && self.color_interpolation == other.color_interpolation
    }
}
