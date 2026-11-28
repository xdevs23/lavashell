// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::BlendRoute;
use crate::error::{CountedValue, VulkanDrawError};
use crate::programs::Brushing;
use lavashell_draw::{
    BackdropBlurPass, BlendMode, BlurEdgeMode, BlurPyramidPlan, Brush, ClipStack, ColorPrimaries,
    CompositePass, ConvexOutline, DrawError, ExecutionPlan, FillRule, GeometryPass, GradientExtend,
    GradientKind, GradientSpec, HuePath, InterpolationSpace, OutlineEdge, PassKind, PathShape,
    PixelExtent, PixelRange, PixelRect, PrimitiveOp, PrimitiveShape, REC2020_LUMA,
    RoundedRectShape, ShadowInterior, ShadowParameters, ShapeArena, SweepDirection, UnitInterval,
    WorkingColor, WorkingImage, narrow_f64_to_f32,
};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

pub(crate) type Words = [u32; 4];

const SHAPE_ROUNDED_RECT: u32 = 0;
const SHAPE_BAND: u32 = 1;
const SHAPE_PATH: u32 = 2;
const SHAPE_SHADOW: u32 = 3;
const SHAPE_INSIDE_CLIPS: u32 = 4;

const BRUSH_SOLID: u32 = 0;
const BRUSH_GRADIENT: u32 = 1;
const BRUSH_UPLOADED: u32 = 2;
const BRUSH_LAYER: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DrawRun {
    pub(crate) brushing: Brushing,
    pub(crate) mode: BlendMode,
    pub(crate) route: BlendRoute,
    pub(crate) instances: Range<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BlurJob {
    pub(crate) read: PixelRange,
    pub(crate) levels: u32,
    pub(crate) edge: BlurEdgeMode,
    pub(crate) radius: u32,
    pub(crate) kernel_at: u32,
}

impl BlurJob {
    pub(crate) const fn passes(&self) -> usize {
        3 * self.levels as usize + 2
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    Geometry {
        target: usize,
        makes_valid: Option<PixelRange>,
        runs: Vec<DrawRun>,
    },
    Backdrop {
        target: usize,
        blur: BlurJob,
        run: DrawRun,
    },
    Composite {
        source: usize,
        destination: usize,
        blur: Option<BlurJob>,
        run: DrawRun,
    },
}

impl Step {
    const fn draws_into(&self) -> usize {
        match self {
            Self::Geometry { target, .. } | Self::Backdrop { target, .. } => *target,
            Self::Composite { destination, .. } => *destination,
        }
    }
}

#[derive(Default)]
pub(crate) struct FrameData {
    pub(crate) instances: Vec<Words>,
    pub(crate) outlines: Vec<Words>,
    pub(crate) paints: Vec<Words>,
    pub(crate) steps: Vec<Step>,
    outline_at: HashMap<usize, u32>,
    clips_at: HashMap<(usize, usize), u32>,
    paths_at: HashMap<usize, u32>,
    gradients_at: HashMap<usize, u32>,
}

struct Instance {
    quad: Words,
    clip_bounds: Words,
    color: Words,
    shape: Words,
    clips: Words,
    paint: Words,
    paint_x: Words,
    paint_y: Words,
}

struct Packing<'frame> {
    data: &'frame mut FrameData,
    shapes: &'frame ShapeArena,
    extent: PixelExtent,
    dual_source: bool,
}

fn bits(value: f64) -> Result<u32, DrawError> {
    Ok(narrow_f64_to_f32(value)?.to_bits())
}

fn floats(values: [f64; 4]) -> Result<Words, DrawError> {
    let [a, b, c, d] = values;
    Ok([bits(a)?, bits(b)?, bits(c)?, bits(d)?])
}

fn index(length: usize) -> Result<u32, VulkanDrawError> {
    u32::try_from(length).map_err(VulkanDrawError::range(CountedValue::FrameDataWords))
}

fn count(length: usize) -> Result<u32, VulkanDrawError> {
    u32::try_from(length).map_err(VulkanDrawError::range(CountedValue::InstanceCount))
}

fn range_edges(range: &PixelRange) -> [f64; 4] {
    [
        f64::from(range.columns.start),
        f64::from(range.rows.start),
        f64::from(range.columns.end),
        f64::from(range.rows.end),
    ]
}

fn rect_edges(rect: PixelRect) -> [f64; 4] {
    [rect.min_x(), rect.min_y(), rect.max_x(), rect.max_y()]
}

pub(crate) fn whole(extent: PixelExtent) -> PixelRange {
    PixelRange {
        columns: 0..extent.width(),
        rows: 0..extent.height(),
    }
}

const fn space_code(space: InterpolationSpace) -> [u32; 2] {
    let hue = match space {
        InterpolationSpace::Oklch(HuePath::Shorter)
        | InterpolationSpace::LinearRec2020
        | InterpolationSpace::Srgb
        | InterpolationSpace::Oklab => 0,
        InterpolationSpace::Oklch(HuePath::Longer) => 1,
        InterpolationSpace::Oklch(HuePath::Increasing) => 2,
        InterpolationSpace::Oklch(HuePath::Decreasing) => 3,
    };
    let coordinates = match space {
        InterpolationSpace::LinearRec2020 => 0,
        InterpolationSpace::Srgb => 1,
        InterpolationSpace::Oklab => 2,
        InterpolationSpace::Oklch(_) => 3,
    };
    [coordinates, hue]
}

const fn extend_code(extend: GradientExtend) -> u32 {
    match extend {
        GradientExtend::Clamp => 0,
        GradientExtend::Repeat => 1,
        GradientExtend::Mirror => 2,
        GradientExtend::Decal => 3,
    }
}

const fn fill_code(rule: FillRule) -> u32 {
    match rule {
        FillRule::NonZero => 0,
        FillRule::EvenOdd => 1,
    }
}

const fn sweep_code(direction: SweepDirection) -> f64 {
    match direction {
        SweepDirection::Clockwise => 1.0,
        SweepDirection::Counterclockwise => -1.0,
    }
}

fn premultiplied(color: WorkingColor) -> Result<Words, DrawError> {
    floats(color.to_premultiplied().channels())
}

impl FrameData {
    pub(crate) fn pack(
        &mut self,
        plan: &ExecutionPlan,
        dual_source: bool,
        held: Option<&WorkingImage>,
    ) -> Result<(), DrawError> {
        self.instances.clear();
        self.outlines.clear();
        self.paints.clear();
        self.steps.clear();
        self.outline_at.clear();
        self.clips_at.clear();
        self.paths_at.clear();
        self.gradients_at.clear();
        let mut packing = Packing {
            data: self,
            shapes: plan.shapes(),
            extent: plan.extent(),
            dual_source,
        };
        packing.header()?;
        for pass in plan.passes() {
            packing.pass(pass, plan)?;
        }
        match held {
            Some(working) if packing.data.keeps_root_pixels() => packing.upload(working),
            Some(_) | None => Ok(()),
        }
    }

    pub(crate) fn keeps_root_pixels(&self) -> bool {
        let first = self.steps.iter().find(|step| step.draws_into() == 0);
        !matches!(
            first,
            Some(Step::Geometry {
                makes_valid: Some(_),
                ..
            })
        )
    }

    pub(crate) fn byte_count(&self) -> usize {
        (self.instances.len() + self.outlines.len() + self.paints.len()) * size_of::<Words>()
    }
}

impl Packing<'_> {
    fn header(&mut self) -> Result<(), DrawError> {
        let rows = ColorPrimaries::Srgb
            .to_primaries(ColorPrimaries::Rec2020)
            .rows();
        for [r, g, b] in rows {
            self.data.paints.push(floats([r, g, b, 0.0])?);
        }
        let [r, g, b] = REC2020_LUMA;
        self.data.paints.push(floats([r, g, b, 0.0])?);
        for (offset, weight) in BlurPyramidPlan::downsample_taps() {
            self.data
                .paints
                .push(floats([f64::from(offset), weight, 0.0, 0.0])?);
        }
        let near = BlurPyramidPlan::upsample_near_weight();
        self.data.paints.push(floats([near, 0.0, 0.0, 0.0])?);
        Ok(())
    }

    fn next_instance(&self) -> Result<u32, VulkanDrawError> {
        count(self.data.instances.len() / 8)
    }

    fn push_instance(&mut self, instance: &Instance) -> Result<Range<u32>, VulkanDrawError> {
        let first = self.next_instance()?;
        self.data.instances.extend([
            instance.quad,
            instance.clip_bounds,
            instance.color,
            instance.shape,
            instance.clips,
            instance.paint,
            instance.paint_x,
            instance.paint_y,
        ]);
        Ok(first..first + 1)
    }

    fn plain(quad: &PixelRange, brush: Words, color: Words) -> Result<Instance, DrawError> {
        Ok(Instance {
            quad: floats(range_edges(quad))?,
            clip_bounds: [0; 4],
            color,
            shape: [SHAPE_INSIDE_CLIPS, 0, 0, 0],
            clips: [0; 4],
            paint: brush,
            paint_x: floats([0.0, 0.0, 0.0, 1.0])?,
            paint_y: [0; 4],
        })
    }

    fn upload(&mut self, working: &WorkingImage) -> Result<(), DrawError> {
        let pixels_at = index(self.data.paints.len())?;
        for pair in working.pixels().chunks(2) {
            let mut words = [0; 4];
            for (slot, pixel) in words.chunks_mut(2).zip(pair) {
                let [r, g, b, a] = pixel.to_f16_bits()?;
                slot[0] = u32::from(r) | (u32::from(g) << 16);
                slot[1] = u32::from(b) | (u32::from(a) << 16);
            }
            self.data.paints.push(words);
        }
        let range = whole(self.extent);
        let brush = [BRUSH_UPLOADED, pixels_at, self.extent.width(), 0];
        let instance = Self::plain(&range, brush, [0; 4])?;
        let instances = self.push_instance(&instance)?;
        self.data.steps.insert(
            0,
            Step::Geometry {
                target: 0,
                makes_valid: Some(range),
                runs: vec![DrawRun {
                    brushing: Brushing::Shape,
                    mode: BlendMode::Src,
                    route: BlendRoute::Replace,
                    instances,
                }],
            },
        );
        Ok(())
    }

    fn pass(&mut self, pass: &PassKind, plan: &ExecutionPlan) -> Result<(), DrawError> {
        match pass {
            PassKind::Geometry(geometry) => self.geometry(geometry, plan),
            PassKind::BackdropBlur(backdrop) => self.backdrop(backdrop),
            PassKind::CompositeTarget(composite) => self.composite(composite),
        }
    }

    fn geometry(&mut self, geometry: &GeometryPass, plan: &ExecutionPlan) -> Result<(), DrawError> {
        {
            let scissor = geometry.scissor();
            let mut runs = Vec::new();
            let mut makes_valid = None;
            if let Some(clear) = geometry.clear()
                && let Some(range) = scissor.pixel_range(self.extent)
            {
                let instance = Self::plain(&range, [BRUSH_SOLID, 0, 0, 0], premultiplied(clear)?)?;
                runs.push(DrawRun {
                    brushing: Brushing::Shape,
                    mode: BlendMode::Src,
                    route: BlendRoute::Replace,
                    instances: self.push_instance(&instance)?,
                });
                makes_valid = Some(range);
            }
            for batch in plan.batches_of(geometry) {
                let route = BlendRoute::of(batch.blend(), self.dual_source);
                let first = self.next_instance()?;
                for op in plan.ops_of(batch) {
                    self.op(op, scissor)?;
                }
                let end = self.next_instance()?;
                match runs.last_mut() {
                    _ if first == end => {}
                    Some(last)
                        if last.route == route
                            && last.brushing == Brushing::Shape
                            && !route.reads_destination() =>
                    {
                        last.instances.end = end;
                    }
                    _ => runs.push(DrawRun {
                        brushing: Brushing::Shape,
                        mode: batch.blend(),
                        route,
                        instances: first..end,
                    }),
                }
            }
            self.data.steps.push(Step::Geometry {
                target: geometry.target().slot(),
                makes_valid,
                runs,
            });
        }
        Ok(())
    }

    fn backdrop(&mut self, backdrop: &BackdropBlurPass) -> Result<(), DrawError> {
        {
            let Some(written) = backdrop.written().pixel_range(self.extent) else {
                return Ok(());
            };
            let region = self.outline(self.shapes.shape(backdrop.region()))?;
            let (clips, clip_bounds) = self.clip(backdrop.clip())?;
            let (tinted, color) = match backdrop.tint() {
                Some(tint) => (1, premultiplied(tint)?),
                None => (0, [0; 4]),
            };
            let instance = Instance {
                quad: floats(range_edges(&written))?,
                clip_bounds,
                color,
                shape: [SHAPE_ROUNDED_RECT, region, 0, 0],
                clips,
                paint: [BRUSH_LAYER, 0, tinted, 0],
                paint_x: floats([0.0, 0.0, 0.0, 1.0])?,
                paint_y: [0; 4],
            };
            let instances = self.push_instance(&instance)?;
            let blur = self.blur(backdrop.plan(), &written)?;
            self.data.steps.push(Step::Backdrop {
                target: backdrop.target().slot(),
                blur,
                run: DrawRun {
                    brushing: Brushing::Layer,
                    mode: BlendMode::Src,
                    route: BlendRoute::of(BlendMode::Src, self.dual_source),
                    instances,
                },
            });
        }
        Ok(())
    }

    fn composite(&mut self, composite: &CompositePass) -> Result<(), DrawError> {
        {
            let Some(bounds) = composite.bounds().pixel_range(self.extent) else {
                return Ok(());
            };
            let (clips, clip_bounds) = self.clip(composite.clip())?;
            let instance = Instance {
                clip_bounds,
                clips,
                paint: [BRUSH_LAYER, 0, 0, 0],
                paint_x: floats([0.0, 0.0, 0.0, composite.opacity().get()])?,
                ..Self::plain(&bounds, [0; 4], [0; 4])?
            };
            let instances = self.push_instance(&instance)?;
            let blur = (composite.blur())
                .map(|plan| self.blur(plan, &bounds))
                .transpose()?;
            self.data.steps.push(Step::Composite {
                source: composite.source().slot(),
                destination: composite.destination().slot(),
                blur,
                run: DrawRun {
                    brushing: Brushing::Layer,
                    mode: composite.blend(),
                    route: BlendRoute::of(composite.blend(), self.dual_source),
                    instances,
                },
            });
        }
        Ok(())
    }

    fn blur(&mut self, plan: BlurPyramidPlan, written: &PixelRange) -> Result<BlurJob, DrawError> {
        let kernel_at = index(self.data.paints.len())?;
        for weight in plan.residual_kernel() {
            self.data.paints.push(floats([weight, 0.0, 0.0, 0.0])?);
        }
        Ok(BlurJob {
            read: plan.read_region(written, self.extent)?,
            levels: plan.downsample_levels(),
            edge: plan.edge_mode(),
            radius: plan.residual_radius(),
            kernel_at,
        })
    }

    fn op(&mut self, op: &PrimitiveOp, scissor: PixelRect) -> Result<(), DrawError> {
        let Some(quad) = (op.visible_bounds())
            .and_then(|bounds| bounds.intersect(scissor))
            .and_then(|drawn| drawn.pixel_range(self.extent))
        else {
            return Ok(());
        };
        let shape = match op.shape() {
            PrimitiveShape::RoundedRect(shape) => [
                SHAPE_ROUNDED_RECT,
                self.outline(self.shapes.shape(*shape))?,
                0,
                0,
            ],
            PrimitiveShape::Band { outer, inner } => [
                SHAPE_BAND,
                self.outline(self.shapes.shape(*outer))?,
                self.outline(self.shapes.shape(*inner))?,
                0,
            ],
            PrimitiveShape::Path(path) => [SHAPE_PATH, self.path(path)?, fill_code(path.rule()), 0],
            PrimitiveShape::Shadow { caster, params } => {
                let caster = self.shapes.shape(*caster);
                let interior = match params.interior() {
                    ShadowInterior::Drawn => 0,
                    ShadowInterior::Cut => 1,
                };
                [
                    SHAPE_SHADOW,
                    self.outline(caster)?,
                    self.shadow(params, caster)?,
                    interior,
                ]
            }
        };
        let (paint, color) = match &op.paint().brush {
            Brush::Solid(color) => ([BRUSH_SOLID, 0, 0, 0], premultiplied(*color)?),
            Brush::Gradient(spec) => ([BRUSH_GRADIENT, self.gradient(spec)?, 0, 0], [0; 4]),
        };
        let [m0, m1, m2, m3, m4, m5] = op.paint_from_device().matrix();
        let opacity = op.group_opacity().map_or(1.0, UnitInterval::get);
        let (clips, clip_bounds) = self.clip(op.clip())?;
        let instance = Instance {
            quad: floats(range_edges(&quad))?,
            clip_bounds,
            color,
            shape,
            clips,
            paint,
            paint_x: floats([m0, m2, m4, opacity])?,
            paint_y: floats([m1, m3, m5, 0.0])?,
        };
        let _drawn_after_the_batch_before: Range<u32> = self.push_instance(&instance)?;
        Ok(())
    }

    fn clip(&mut self, clip: Option<ClipStack>) -> Result<(Words, Words), DrawError> {
        let Some(clip) = clip else {
            return Ok(([0; 4], [0; 4]));
        };
        let shapes = self.shapes.clip_shapes(clip);
        let key = (shapes.as_ptr().addr(), shapes.len());
        let at = if let Some(at) = self.data.clips_at.get(&key) {
            *at
        } else {
            let outlines = (shapes.iter())
                .map(|shape| self.outline(shape))
                .collect::<Result<Vec<_>, _>>()?;
            let at = index(self.data.outlines.len())?;
            (self.data.outlines).extend(outlines.into_iter().map(|outline| [outline, 0, 0, 0]));
            let _first_list_of_clip = self.data.clips_at.insert(key, at);
            at
        };
        Ok((
            [at, count(shapes.len())?, 1, 0],
            floats(rect_edges(clip.bounds()))?,
        ))
    }

    fn outline(&mut self, shape: &RoundedRectShape) -> Result<u32, DrawError> {
        let key = std::ptr::from_ref(shape).addr();
        if let Some(at) = self.data.outline_at.get(&key) {
            return Ok(*at);
        }
        let outline = ConvexOutline::of(shape);
        let at = index(self.data.outlines.len())?;
        let outlines = &mut self.data.outlines;
        outlines.push(floats(rect_edges(outline.bounds()))?);
        outlines.push([count(outline.pieces().len())?, 0, 0, 0]);
        for piece in outline.pieces() {
            let (low, high) = piece.rows();
            let (side, x, tail) = match piece.edge() {
                OutlineEdge::Line(line) => {
                    let (x, y) = line.point();
                    (0.0, x, [y, line.dx_dy(), 0.0, 0.0])
                }
                OutlineEdge::Ellipse(branch) => {
                    let (center_x, center_y) = branch.center();
                    (
                        branch.side().sign(),
                        center_x,
                        [center_y, branch.slope(), branch.width(), branch.reach()],
                    )
                }
            };
            outlines.push(floats([low, high, side, x])?);
            outlines.push(floats(tail)?);
        }
        let _first_outline_of_shape = self.data.outline_at.insert(key, at);
        Ok(at)
    }

    fn path(&mut self, path: &PathShape) -> Result<u32, DrawError> {
        let segments = path.segments();
        let key = segments.as_ptr().addr();
        if let Some(at) = self.data.paths_at.get(&key) {
            return Ok(*at);
        }
        let at = index(self.data.outlines.len())?;
        let outlines = &mut self.data.outlines;
        outlines.push(floats(rect_edges(path.bounds()))?);
        outlines.push([count(segments.len())?, 0, 0, 0]);
        for segment in segments {
            let ([x0, y0], [x1, y1]) = (segment.start(), segment.end());
            outlines.push(floats([x0, y0, x1, y1])?);
        }
        let _first_record_of_path = self.data.paths_at.insert(key, at);
        Ok(at)
    }

    fn shadow(
        &mut self,
        params: &ShadowParameters,
        caster: &RoundedRectShape,
    ) -> Result<u32, DrawError> {
        let at = index(self.data.paints.len())?;
        let [m0, m1, m2, m3, m4, m5] = params.local_from_device().matrix();
        let [top_left, top_right, bottom_right, bottom_left] = (caster.radii())
            .clockwise_from_top_left()
            .map(|radius| [radius.x(), radius.y()]);
        let paints = &mut self.data.paints;
        paints.push(floats([m0, m2, m4, params.sigma().get()])?);
        paints.push(floats([m1, m3, m5, params.reach()])?);
        paints.push(floats(rect_edges(caster.rect()))?);
        for [first, second] in [[top_left, top_right], [bottom_right, bottom_left]] {
            paints.push(floats([first[0], first[1], second[0], second[1]])?);
        }
        Ok(at)
    }

    fn gradient(&mut self, spec: &Arc<GradientSpec>) -> Result<u32, DrawError> {
        let key = Arc::as_ptr(spec).addr();
        if let Some(at) = self.data.gradients_at.get(&key) {
            return Ok(*at);
        }
        let at = index(self.data.paints.len())?;
        let (kind, a, b) = match spec.kind() {
            GradientKind::Linear { start, end } => {
                (0, [start.x(), start.y(), end.x(), end.y()], [0.0; 4])
            }
            GradientKind::Radial { center, radius } => {
                (1, [center.x(), center.y(), radius.get(), 0.0], [0.0; 4])
            }
            GradientKind::Sweep {
                center,
                start_angle,
                span,
                direction,
            } => (
                2,
                [center.x(), center.y(), start_angle.get(), span.get()],
                [sweep_code(direction), 0.0, 0.0, 0.0],
            ),
            GradientKind::TwoPointConical {
                start_center,
                start_radius,
                end_center,
                end_radius,
            } => (
                3,
                [start_center.x(), start_center.y(), start_radius.get(), 0.0],
                [end_center.x(), end_center.y(), end_radius.get(), 0.0],
            ),
        };
        let space = spec.interpolation();
        let [coordinates, hue] = space_code(space);
        let stops: Vec<_> = spec.stops().iter().collect();
        let paints = &mut self.data.paints;
        paints.push([kind, extend_code(spec.extend()), coordinates, hue]);
        paints.push([at + 4, count(stops.len())?, 0, 0]);
        paints.push(floats(a)?);
        paints.push(floats(b)?);
        for stop in stops {
            let color = stop.color();
            let [c0, c1, c2] = space.coordinates_of(color.rgb());
            paints.push(floats([c0, c1, c2, color.alpha().get()])?);
            paints.push(premultiplied(color)?);
            paints.push(floats([stop.position().get(), 0.0, 0.0, 0.0])?);
        }
        let _first_record_of_gradient = self.data.gradients_at.insert(key, at);
        Ok(at)
    }
}
