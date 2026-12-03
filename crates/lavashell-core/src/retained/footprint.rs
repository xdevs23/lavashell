// SPDX-License-Identifier: GPL-3.0-only
use super::{DrawCommand, Extent, Rect};
use crate::effects::{BlendMode, blur_reach};
use crate::output::finest_step;
use crate::scene::{Affine, Brush, SaveStackChange, path_points};
use crate::shape::{Corners, Shape};
use crate::units::Dp;

#[derive(Clone, Debug, PartialEq)]
pub struct Footprint {
    pub output: Option<Extent>,
    cover: Option<Cover>,
    pub cacheable: bool,
    pub paints_backdrops: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cover {
    rect: Rect,
    inner: Option<Extent>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the commands restore a drawing state that they never saved")]
pub struct UnbalancedRestore;

#[derive(Clone, Copy)]
struct Scope {
    transform: Affine,
    reach: Dp,
}

impl Scope {
    fn follow(&mut self, command: &DrawCommand) {
        match command {
            DrawCommand::Transform(affine) => self.transform = self.transform.then(*affine),
            DrawCommand::EffectLayer { blur, filter, .. } => {
                let spread = blur.get() * blur_reach(finest_step())
                    + filter
                        .as_ref()
                        .map_or(Dp::ZERO, |filter| filter.outset.get());
                self.reach += spread * self.transform.stretch();
            }
            _ => {}
        }
    }
}

struct Scopes {
    saved: Vec<Scope>,
    current: Scope,
}

impl Scopes {
    fn new() -> Self {
        Self {
            saved: Vec::new(),
            current: Scope {
                transform: Affine::IDENTITY,
                reach: Dp::ZERO,
            },
        }
    }

    fn change(&mut self, change: SaveStackChange) -> Result<(), UnbalancedRestore> {
        match change {
            SaveStackChange::Push => self.saved.push(self.current),
            SaveStackChange::Pop => self.current = self.saved.pop().ok_or(UnbalancedRestore)?,
            SaveStackChange::Unchanged => {}
        }
        Ok(())
    }
}

impl Footprint {
    pub fn analyze(commands: &[DrawCommand]) -> Result<Self, UnbalancedRestore> {
        let mut result = Self {
            output: None,
            cover: (commands.first().and_then(opaque_rectangle))
                .map(|rect| Cover { rect, inner: None }),
            cacheable: true,
            paints_backdrops: false,
        };
        let mut scopes = Scopes::new();
        for (index, command) in commands.iter().enumerate() {
            result.cacheable &= !command.is_transient();
            result.paints_backdrops |= matches!(command, DrawCommand::Backdrop { .. });
            scopes.change(command.save_stack_change())?;
            scopes.current.follow(command);
            let Scope { transform, reach } = scopes.current;
            let Some(Painted { output, read }) = painted(command, transform, reach) else {
                continue;
            };
            let output = output.mapped(transform).outset(reach);
            if index > 0 {
                result.cover = result.cover.and_then(|cover| {
                    let inside = output.inside(cover.rect)
                        && read.is_none_or(|read| read.inside(cover.rect));
                    let inner = [read, cover.inner]
                        .into_iter()
                        .flatten()
                        .fold(output, Extent::union);
                    inside.then_some(Cover {
                        inner: Some(inner),
                        ..cover
                    })
                });
            }
            result.output = Some(
                result
                    .output
                    .map_or(output, |painted| painted.union(output)),
            );
        }
        Ok(result)
    }

    #[must_use]
    pub fn opaque(&self, pixel: Dp) -> Option<Rect> {
        let cover = self.cover?;
        (cover.inner)
            .is_none_or(|inner| inner.outset(pixel).inside(cover.rect))
            .then_some(cover.rect)
    }
}

struct Painted {
    output: Extent,
    read: Option<Extent>,
}

impl Painted {
    fn output(output: impl Into<Extent>) -> Self {
        Self {
            output: output.into(),
            read: None,
        }
    }
}

fn painted(command: &DrawCommand, transform: Affine, reach: Dp) -> Option<Painted> {
    let painted = match command {
        DrawCommand::Shadow { shape, shadow } => {
            Painted::output(shape.bounds().outset(shadow.reach(finest_step())))
        }
        DrawCommand::Stroke { shape, stroke } => {
            Painted::output(shape.bounds().outset(stroke.reach()))
        }
        DrawCommand::Fill { shape, .. } => Painted::output(shape.bounds()),
        DrawCommand::ShaderFill { shape, .. } => Painted::output(shape.rect),
        DrawCommand::Backdrop { shape, effect } => {
            let bounds = shape.bounds();
            let read = Extent::from(bounds.outset(effect.reach(finest_step())));
            Painted {
                output: bounds.into(),
                read: Some(read.mapped(transform)),
            }
        }
        DrawCommand::EffectLayer { bounds, blend, .. } => Painted {
            output: (*bounds).into(),
            read: (*blend != BlendMode::SourceOver)
                .then(|| Extent::from(*bounds).mapped(transform).outset(reach)),
        },
        DrawCommand::Text { rect, .. } | DrawCommand::PrivateText { rect, .. } => {
            Painted::output(*rect)
        }
        DrawCommand::Image { destination, .. } | DrawCommand::StreamImage { destination, .. } => {
            Painted::output(*destination)
        }
        DrawCommand::Circle { center, radius, .. } => Painted::output(Rect::new(
            center.x - *radius,
            center.y - *radius,
            *radius * 2.0,
            *radius * 2.0,
        )),
        DrawCommand::Path {
            start,
            segments,
            stroke,
            ..
        } => {
            let path = Rect::bounding(path_points(*start, segments))?;
            Painted::output(path.outset(stroke.unwrap_or(Dp::ZERO).abs()))
        }
        _ => return None,
    };
    Some(painted)
}

fn opaque_rectangle(command: &DrawCommand) -> Option<Rect> {
    let DrawCommand::Fill {
        shape: Shape::Rounded(shape),
        brush: Brush::Solid(color),
    } = command
    else {
        return None;
    };
    let Extent::Within(rect) = Extent::from(shape.rect) else {
        return None;
    };
    let area = rect.width > Dp::ZERO && rect.height > Dp::ZERO;
    (area && shape.corners == Corners::default() && color.alpha() >= 1.0).then_some(rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{
        Backdrop, BorderPlacement, Glass, ShaderFill, ShaderFillId, Shadow, Stroke,
    };
    use crate::geometry::{Color, PixelSize, Point};
    use crate::image::{StreamId, StreamImage};
    use crate::protected_text::ProtectedText;
    use crate::scene::TextStyle;
    use crate::shape::{RoundedRect, Shape};
    use crate::test_error::{Required, TestResult};
    use crate::units::{Density, DpExt, NonNegative, NonNegativeDp, PxExt, SpExt};

    fn style() -> TextStyle<Dp> {
        TextStyle::new("sans-serif", 14.sp(), Color::WHITE).resolve_unscaled()
    }

    #[test]
    fn revealed_private_text_is_never_cached() -> TestResult {
        let private = ProtectedText::new();
        assert_eq!(private.replace(0..0, "synthetic"), 9);
        private.set_revealed(true);
        let bounds = Rect::new(0.dp(), 0.dp(), 100.dp(), 40.dp());
        let revealed = Footprint::analyze(&[DrawCommand::PrivateText {
            text: private.presentation('•').required("presentation")?,
            rect: bounds,
            style: style().into(),
        }])?;
        assert!(!revealed.cacheable);
        let plain = Footprint::analyze(&[text(bounds)])?;
        assert!(plain.cacheable);
        Ok(())
    }

    #[test]
    fn packets_with_a_stream_image_paint_its_destination_and_are_never_cached() -> TestResult {
        let destination = Rect::new(10.dp(), 5.dp(), 60.dp(), 30.dp());
        let stream = DrawCommand::StreamImage {
            image: StreamImage {
                stream: StreamId::default(),
                generation: 1,
                size: PixelSize::new(120, 60),
            },
            destination,
            frame: Rect::from_size(destination.size()),
        };
        let footprint = Footprint::analyze(&[stream])?;
        assert!(!footprint.cacheable);
        assert!(covers(footprint.output, destination));
        Ok(())
    }

    fn covers(outer: Option<Extent>, inner: Rect) -> bool {
        matches!(outer, Some(Extent::Within(outer)) if Extent::from(inner).inside(outer))
    }

    fn fill(rect: Rect) -> DrawCommand {
        DrawCommand::Fill {
            shape: rect.into(),
            brush: Color::WHITE.into(),
        }
    }

    fn text(rect: Rect) -> DrawCommand {
        DrawCommand::Text {
            text: "ordinary".into(),
            rect,
            style: style().into(),
        }
    }

    #[test]
    fn a_packet_that_paints_inside_its_first_opaque_fill_is_covered_by_it() -> TestResult {
        let card = Rect::new(4.dp(), 4.dp(), 40.dp(), 30.dp());
        let inside = Rect::new(6.dp(), 6.dp(), 36.dp(), 26.dp());
        let footprint = Footprint::analyze(&[
            fill(card),
            DrawCommand::Save,
            DrawCommand::Opacity(0.5),
            fill(inside),
            DrawCommand::Restore,
            text(inside),
        ])?;
        assert_eq!(footprint.opaque(Density::ONE.to_dp(1.px())), Some(card));
        Ok(())
    }

    #[test]
    fn a_first_fill_that_is_translucent_rounded_or_painted_past_covers_nothing() -> TestResult {
        let card = Rect::new(4.dp(), 4.dp(), 40.dp(), 30.dp());
        let translucent = DrawCommand::Fill {
            shape: card.into(),
            brush: Color::WHITE.with_alpha(0.99).into(),
        };
        let rounded = DrawCommand::Fill {
            shape: Shape::rounded(card, 1.dp()),
            brush: Color::WHITE.into(),
        };
        let edge = text(Rect::new(4.dp(), 6.dp(), 36.dp(), 26.dp()));
        let glass = DrawCommand::Backdrop {
            shape: Rect::new(10.dp(), 10.dp(), 20.dp(), 10.dp()).into(),
            effect: Backdrop::glass(
                8.dp(),
                Glass {
                    refraction: NonNegativeDp::try_new(12.dp())?,
                    dispersion: NonNegativeDp::try_new(0.7.dp())?,
                    rim: NonNegative::try_new(0.14)?,
                },
            )?,
        };
        for commands in [
            vec![translucent],
            vec![rounded],
            vec![fill(card), edge],
            vec![fill(card), glass],
            vec![text(card), fill(card)],
        ] {
            let opaque = Footprint::analyze(&commands)?.opaque(Density::ONE.to_dp(1.px()));
            assert_eq!(opaque, None, "{commands:?}");
        }
        Ok(())
    }

    #[test]
    fn a_shader_fill_paints_its_rounded_rectangle_reads_nothing_and_covers_nothing() -> TestResult {
        let card = Rect::new(4.dp(), 6.dp(), 40.dp(), 30.dp());
        let waves = DrawCommand::ShaderFill {
            shape: RoundedRect::new(card, Corners::all(Dp::ZERO)),
            fill: ShaderFill {
                id: ShaderFillId(2),
                parameters: vec![0.5],
            },
        };
        let footprint = Footprint::analyze(&[waves])?;
        assert!(covers(footprint.output, card));
        assert!(!footprint.paints_backdrops);
        assert_eq!(footprint.opaque(Density::ONE.to_dp(1.px())), None);
        Ok(())
    }

    #[test]
    fn commands_under_a_transform_paint_their_mapped_rectangle() -> TestResult {
        let quarter_turn = Affine {
            xx: 0.0,
            xy: -1.0,
            yx: 1.0,
            yy: 0.0,
            translation: Point::default(),
        };
        let footprint = Footprint::analyze(&[
            DrawCommand::Save,
            DrawCommand::Transform(quarter_turn),
            fill(Rect::new(0.dp(), 0.dp(), 20.dp(), 10.dp())),
            DrawCommand::Restore,
            fill(Rect::new(1.dp(), 1.dp(), 2.dp(), 2.dp())),
        ])?;
        let painted = Rect::new(-10.dp(), 0.dp(), 13.dp(), 20.dp());
        assert_eq!(footprint.output, Some(Extent::Within(painted)));
        Ok(())
    }

    #[test]
    fn a_blur_under_a_scale_spreads_by_the_scaled_reach() -> TestResult {
        let rect = Rect::new(0.dp(), 0.dp(), 10.dp(), 10.dp());
        let footprint = Footprint::analyze(&[
            DrawCommand::Save,
            DrawCommand::Transform(Affine::scale(2.0, 2.0)),
            DrawCommand::EffectLayer {
                bounds: rect,
                blend: BlendMode::SourceOver,
                blur: NonNegativeDp::try_new(1.dp())?,
                filter: None,
            },
            fill(rect),
            DrawCommand::Restore,
            DrawCommand::Restore,
        ])?;
        let mapped = Rect::new(0.dp(), 0.dp(), 20.dp(), 20.dp());
        let painted = mapped.outset(1.dp() * blur_reach(finest_step()) * 2.0);
        assert_eq!(footprint.output, Some(Extent::Within(painted)));
        Ok(())
    }

    #[test]
    fn commands_that_paint_nothing_have_no_output() -> TestResult {
        let footprint = Footprint::analyze(&[
            DrawCommand::Save,
            DrawCommand::Transform(Affine::scale(2.0, 2.0)),
            DrawCommand::Restore,
        ])?;
        assert_eq!(footprint.output, None);
        Ok(())
    }

    #[test]
    fn a_restore_without_a_save_is_an_error() {
        let unbalanced = Footprint::analyze(&[
            DrawCommand::Save,
            DrawCommand::Restore,
            DrawCommand::Restore,
        ]);
        assert_eq!(unbalanced, Err(UnbalancedRestore));
    }

    #[test]
    fn geometry_past_finite_numbers_paints_everywhere_and_covers_nothing() -> TestResult {
        let footprint = Footprint::analyze(&[
            fill(Rect::new(-Dp::MAX, 0.dp(), 1.dp(), 1.dp())),
            fill(Rect::new(Dp::MAX - 1.dp(), 0.dp(), 1.dp(), 1.dp())),
        ])?;
        assert_eq!(footprint.output, Some(Extent::Everywhere));
        assert_eq!(footprint.opaque(Density::ONE.to_dp(1.px())), None);
        Ok(())
    }

    #[test]
    fn a_packet_paints_backdrops_only_when_it_holds_a_backdrop_command() -> TestResult {
        let bounds = Rect::new(0.dp(), 0.dp(), 10.dp(), 10.dp());
        let frosted = Footprint::analyze(&[
            fill(bounds),
            DrawCommand::Backdrop {
                shape: bounds.into(),
                effect: Backdrop::blur(3.dp())?,
            },
        ])?;
        assert!(frosted.paints_backdrops);
        let multiplied = Footprint::analyze(&[
            DrawCommand::EffectLayer {
                bounds,
                blur: NonNegativeDp::ZERO,
                filter: None,
                blend: BlendMode::Multiply,
            },
            fill(bounds),
            DrawCommand::Restore,
        ])?;
        assert!(!multiplied.paints_backdrops);
        Ok(())
    }

    #[test]
    fn footprints_cover_every_pixel_that_effects_read_or_paint() -> TestResult {
        let bounds = Rect::new(0.dp(), 0.dp(), 10.dp(), 10.dp());
        let shape = Shape::rounded(bounds, 2.dp());
        let analyze = |command| Footprint::analyze(&[command]);
        let glass = Glass {
            refraction: NonNegativeDp::try_new(300.dp())?,
            dispersion: NonNegativeDp::try_new(20.dp())?,
            rim: NonNegative::ZERO,
        };
        let effect = Backdrop::glass(200.dp(), glass)?;
        let lens = 300.dp() + 20.dp();
        let read = bounds.outset(200.dp() * blur_reach(finest_step()) + lens);
        let under_glass = Footprint::analyze(&[
            fill(read),
            DrawCommand::Backdrop {
                shape: shape.clone(),
                effect,
            },
        ])?;
        assert_eq!(under_glass.opaque(0.001.dp()), None);
        let offset = Point::new(-30.dp(), 12.dp());
        let shadow = Shadow::new(Color::WHITE, 6.dp(), offset)?.spread(4.dp())?;
        let painted = bounds
            .translated(offset)
            .outset(4.dp() + 6.dp() * blur_reach(finest_step()));
        let output = analyze(DrawCommand::Shadow {
            shape: shape.clone(),
            shadow,
        });
        assert!(covers(output?.output, painted));
        for (placement, beyond) in [
            (BorderPlacement::Outside, 8.dp()),
            (BorderPlacement::Center, 4.dp()),
        ] {
            let stroke = Stroke::new(Color::WHITE, 8.dp())?.placement(placement);
            let output = analyze(DrawCommand::Stroke {
                shape: shape.clone(),
                stroke,
            });
            assert!(covers(output?.output, bounds.outset(beyond)));
        }
        Ok(())
    }
}
