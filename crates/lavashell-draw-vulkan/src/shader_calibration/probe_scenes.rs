// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{
    AffineTransform, CornerRadii, DrawError, ExecutionPlan, FieldArea, FieldMember, FillRule,
    FramePlanner, FrameSession, GradientExtend, GradientKind, GradientSpec, GradientStop,
    GradientStops, InterpolationSpace, LARGEST_FRAMEBUFFER_PX, LeafDraft, NonNegativeScalar, Paint,
    PathCommand, PathContour, PathData, PixelExtent, PixelRect, PositiveScalar, RoundedBox,
    RoundedRect, RoundedShadow, ShadowInterior, TimingLabel, UnionField, UnitInterval, VectorPoint,
    WorkingColor,
};
use lavashell_draw_shaders::MenuGroup;
use std::num::TryFromIntError;
use std::sync::Arc;
use std::time::Duration;

pub(super) const PROBE_SIDE: u32 = 256;
pub(super) const SMALLEST_CLASS_SIDE: u32 = 16;
const STAIRCASE_STEPS: u32 = 64;
const STAIRCASE_QUAD_SIDE: u32 = 8;
const STAIRCASE_STRIDE: u32 = 3;
pub(super) const PROBE_FRAME: TimingLabel = TimingLabel::numbered(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct ProbeSize {
    pub(super) class_side: u32,
    pub(super) layers: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PredictedProbeTime {
    pub(super) classes_at_warming: Duration,
    pub(super) staircases_per_layer: Duration,
    pub(super) slowest_class_at_warming: Duration,
    pub(super) slowest_staircase_per_layer: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProbeFit {
    Size(ProbeSize),
    StaircasesExceedBudget,
    ClassesExceedBudget,
    SingleFrameExceedsBudget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ProbeScene {
    Class(MenuGroup),
    Staircase(MenuGroup),
}

struct ClassPiece {
    class: MenuGroup,
    gradient: Paint,
    path: Arc<PathData>,
}

impl ProbeScene {
    pub(super) fn plan(self, size: ProbeSize) -> Result<ExecutionPlan, DrawError> {
        let extent = PixelExtent::new(PROBE_SIDE, PROBE_SIDE)?;
        let mut session = FrameSession::default();
        let mut draft = session.begin(extent);
        draft.clear(WorkingColor::from_srgb_u8(16, 18, 24, 255));
        draft.time_whole_frame(PROBE_FRAME);
        let mut drawn = Ok(());
        draft.draw(|leaf| drawn = self.record(leaf, size));
        drawn?;
        FramePlanner::default().plan(draft.finish_borrowed())
    }

    fn record(self, leaf: &mut LeafDraft, size: ProbeSize) -> Result<(), DrawError> {
        match self {
            Self::Class(class) => {
                let length = f64::from(size.class_side);
                let piece = ClassPiece::of(class, length)?;
                let square = PixelRect::from_origin_size(0.0, 0.0, length, length)?;
                for _ in 0..size.layers {
                    piece.record(leaf, square)?;
                }
            }
            Self::Staircase(class) => {
                let piece = ClassPiece::of(class, f64::from(STAIRCASE_QUAD_SIDE))?;
                let quad = f64::from(STAIRCASE_QUAD_SIDE);
                for _ in 0..size.layers {
                    for step in 0..STAIRCASE_STEPS {
                        let at = f64::from(step * STAIRCASE_STRIDE);
                        let rect = PixelRect::from_origin_size(at, at, quad, quad)?;
                        if step % 2 == 0 {
                            piece.record(leaf, rect)?;
                        } else {
                            piece.record_full_class_field(leaf, rect)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

impl ProbeSize {
    pub(super) const WARMING: Self = Self {
        class_side: 64,
        layers: 1,
    };

    pub(super) const LARGEST: Self = Self {
        class_side: PROBE_SIDE,
        layers: LARGEST_FRAMEBUFFER_PX / PROBE_SIDE,
    };

    pub(super) fn within(
        budget: Duration,
        frame_budget: Duration,
        predicted: PredictedProbeTime,
    ) -> Result<ProbeFit, TryFromIntError> {
        let budget = budget.as_nanos();
        let frame_budget = frame_budget.as_nanos();
        let classes = predicted.classes_at_warming.as_nanos();
        let staircases = predicted.staircases_per_layer.as_nanos();
        let slowest_class = predicted.slowest_class_at_warming.as_nanos();
        let slowest_staircase = predicted.slowest_staircase_per_layer.as_nanos();
        let Some(for_classes) = budget.checked_sub(staircases).filter(|left| *left > 0) else {
            return Ok(ProbeFit::StaircasesExceedBudget);
        };
        let warming = u128::from(Self::WARMING.class_pixels());
        let whole = u128::from(PROBE_SIDE) * u128::from(PROBE_SIDE);
        let smallest = u128::from(SMALLEST_CLASS_SIDE) * u128::from(SMALLEST_CLASS_SIDE);
        let in_one_layer = (for_classes * warming).checked_div(classes);
        let total_affordable = (in_one_layer.filter(|pixels| *pixels < whole)).or_else(|| {
            (budget * warming * whole).checked_div(classes * whole + staircases * warming)
        });
        let class_frame_affordable = (frame_budget * warming).checked_div(slowest_class);
        let staircase_frame_affordable = frame_budget
            .checked_div(slowest_staircase)
            .map(|layers| layers.saturating_mul(whole));
        let frame_affordable = [class_frame_affordable, staircase_frame_affordable]
            .into_iter()
            .flatten()
            .min();
        if frame_affordable.is_some_and(|pixels| pixels < smallest) {
            return Ok(ProbeFit::SingleFrameExceedsBudget);
        }
        if total_affordable.is_some_and(|pixels| pixels < smallest) {
            return Ok(ProbeFit::ClassesExceedBudget);
        }
        let affordable = [total_affordable, frame_affordable]
            .into_iter()
            .flatten()
            .min();
        Self::fitting(affordable).map(ProbeFit::Size)
    }

    fn fitting(affordable: Option<u128>) -> Result<Self, TryFromIntError> {
        let largest = Self::LARGEST.class_pixels();
        let pixels = affordable.map_or(Ok(largest), |pixels| {
            u64::try_from(pixels.min(u128::from(largest)))
        })?;
        let whole = u64::from(PROBE_SIDE) * u64::from(PROBE_SIDE);
        Ok(if pixels >= whole {
            Self {
                class_side: PROBE_SIDE,
                layers: u32::try_from(pixels / whole)?,
            }
        } else {
            Self {
                class_side: u32::try_from(pixels.isqrt())?,
                layers: 1,
            }
        })
    }

    pub(super) fn class_pixels(self) -> u64 {
        u64::from(self.class_side) * u64::from(self.class_side) * u64::from(self.layers)
    }

    pub(super) fn staircase_class_pixels(self) -> u64 {
        let pixels = STAIRCASE_STEPS.div_ceil(2) * STAIRCASE_QUAD_SIDE * STAIRCASE_QUAD_SIDE;
        u64::from(pixels) * u64::from(self.layers)
    }

    pub(super) fn staircase_switches(self) -> u64 {
        (u64::from(STAIRCASE_STEPS) * u64::from(self.layers)).saturating_sub(1)
    }
}

fn translucent() -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(200, 120, 60, 96))
}

fn point(x: f64, y: f64) -> Result<VectorPoint, DrawError> {
    Ok(VectorPoint::new(x, y)?)
}

fn path_in(rect: PixelRect) -> Result<Arc<PathData>, DrawError> {
    let (left, top) = (rect.min_x(), rect.min_y());
    let (right, bottom) = (rect.max_x(), rect.max_y());
    let middle = f64::midpoint(left, right);
    Ok(Arc::new(PathData::from_contours(vec![PathContour::new(
        vec![
            PathCommand::MoveTo(point(middle, top)?),
            PathCommand::LineTo(point(right, bottom)?),
            PathCommand::QuadTo(
                point(middle, top + (bottom - top) / 2.0)?,
                point(left, bottom)?,
            ),
            PathCommand::Close,
        ],
    )])))
}

fn gradient(side: f64) -> Result<Paint, DrawError> {
    let mid = UnitInterval::new(0.5)?;
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(250, 90, 40, 96),
        ),
        vec![
            GradientStop::new(mid, WorkingColor::from_srgb_u8(250, 90, 40, 96)),
            GradientStop::new(mid, WorkingColor::from_srgb_u8(40, 120, 240, 96)),
            GradientStop::new(
                UnitInterval::ONE,
                WorkingColor::from_srgb_u8(40, 120, 240, 96),
            ),
        ],
    )?;
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: point(0.0, 0.0)?,
            end: point(side, side)?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?)))
}

fn fused_pair(rect: PixelRect, radius: f64) -> Result<Arc<UnionField>, DrawError> {
    let width = rect.width() * 0.6;
    let corners = CornerRadii::uniform(radius)?;
    let half = |min_x: f64| {
        let side = PixelRect::from_origin_size(min_x, rect.min_y(), width, rect.height())?;
        Ok::<_, DrawError>(FieldMember::Rounded(RoundedBox::of(&RoundedRect::new(
            side, corners,
        ))?))
    };
    Ok(Arc::new(UnionField::new(
        half(rect.min_x())?,
        vec![half(rect.max_x() - width)?],
        NonNegativeScalar::new(radius)?,
    )?))
}

impl ClassPiece {
    fn of(class: MenuGroup, side: f64) -> Result<Self, DrawError> {
        Ok(Self {
            class,
            gradient: gradient(side)?,
            path: path_in(PixelRect::from_origin_size(0.0, 0.0, side, side)?)?,
        })
    }

    fn record_full_class_field(
        &self,
        leaf: &mut LeafDraft,
        rect: PixelRect,
    ) -> Result<(), DrawError> {
        let radius = rect.width().min(rect.height()) / 8.0;
        leaf.fill_field(
            fused_pair(rect, radius)?,
            FieldArea::INSIDE,
            self.gradient.clone(),
        );
        Ok(())
    }

    fn record(&self, leaf: &mut LeafDraft, rect: PixelRect) -> Result<(), DrawError> {
        let radius = rect.width().min(rect.height()) / 8.0;
        let rounded = RoundedRect::new(rect, CornerRadii::uniform(radius)?);
        let tilted = || -> Result<AffineTransform, DrawError> {
            let center_x = f64::midpoint(rect.min_x(), rect.max_x());
            let center_y = f64::midpoint(rect.min_y(), rect.max_y());
            AffineTransform::translation(center_x, center_y)?
                .concat(AffineTransform::rotation(0.05)?)?
                .concat(AffineTransform::translation(-center_x, -center_y)?)
        };
        let inset_clip = || -> Result<RoundedRect, DrawError> {
            let inset = radius / 2.0;
            Ok(RoundedRect::new(
                PixelRect::from_edges(
                    rect.min_x() + inset,
                    rect.min_y() + inset,
                    rect.max_x() - inset,
                    rect.max_y() - inset,
                )?,
                CornerRadii::uniform(radius)?,
            ))
        };
        match self.class {
            MenuGroup::Rects => leaf.fill_rounded_rect(rounded, translucent()),
            MenuGroup::PureShadows => {
                let shadow = RoundedShadow {
                    caster: rounded,
                    sigma: PositiveScalar::new(radius / 2.0)?,
                    color: WorkingColor::from_srgb_u8(0, 0, 0, 96),
                    interior: ShadowInterior::Drawn,
                };
                leaf.transformed(tilted()?, |inside| inside.rounded_shadow(shadow));
            }
            MenuGroup::RectGradients => {
                leaf.fill_rounded_rect(rounded, self.gradient.clone());
            }
            MenuGroup::Curves => {
                leaf.transformed(tilted()?, |inside| {
                    inside.fill_rounded_rect(rounded, translucent());
                });
            }
            MenuGroup::Shadows => {
                let shadow = RoundedShadow {
                    caster: rounded,
                    sigma: PositiveScalar::new(radius / 2.0)?,
                    color: WorkingColor::from_srgb_u8(0, 0, 0, 96),
                    interior: ShadowInterior::Cut,
                };
                leaf.transformed(tilted()?, |inside| inside.rounded_shadow(shadow));
            }
            MenuGroup::Gradients => {
                leaf.transformed(tilted()?, |inside| {
                    inside.fill_rounded_rect(rounded, self.gradient.clone());
                });
            }
            MenuGroup::Fields => {
                leaf.fill_field(fused_pair(rect, radius)?, FieldArea::INSIDE, translucent());
            }
            MenuGroup::Clipped => {
                leaf.clipped(inset_clip()?, |inside| {
                    inside.fill_rounded_rect(rounded, translucent());
                });
            }
            MenuGroup::Paths => {
                let translate = AffineTransform::translation(rect.min_x(), rect.min_y())?;
                leaf.clipped(inset_clip()?, |clipped| {
                    clipped.transformed(translate, |inside| {
                        inside.fill_path(Arc::clone(&self.path), FillRule::NonZero, translucent());
                    });
                });
            }
            MenuGroup::ClippedGradients => {
                leaf.clipped(inset_clip()?, |inside| {
                    inside.fill_rounded_rect(rounded, self.gradient.clone());
                });
            }
            MenuGroup::Full => {
                let translate = AffineTransform::translation(rect.min_x(), rect.min_y())?;
                leaf.clipped(inset_clip()?, |clipped| {
                    clipped.transformed(translate, |inside| {
                        inside.fill_path(
                            Arc::clone(&self.path),
                            FillRule::NonZero,
                            self.gradient.clone(),
                        );
                    });
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
