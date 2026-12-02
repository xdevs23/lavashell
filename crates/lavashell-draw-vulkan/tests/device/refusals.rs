// SPDX-License-Identifier: GPL-3.0-only
use super::external_images::{EncodedImage, srgb_encoded};
use super::programs::{ProgramInput, ProgramsByInput, dimmed_layer};
use super::render_target::{WORKING_OUTPUT, held_render_target};
use super::{TestDevice, VulkanTestFailure, record, rect, rounded, with_test_device};
use lavashell_draw::{
    AffineTransform, BackdropBlur, BlendMode, BlurEdgeMode, Brush, CanvasBackend, Clip, ClipShape,
    ClipSide, CommandKind, DrawError, ExecutionPlan, ExternalAlpha, ExternalColor, FillRule,
    FiniteScalar, FramePlanner, FrameSession, GlyphFaceId, GlyphMaskKey, GlyphMaskKind, GlyphMasks,
    GlyphPositioning, GlyphRun, GradientExtend, GradientKind, GradientSpec, GradientStop,
    GradientStops, Group, GroupLayer, HostTarget, ImageBrush, ImageFilter, ImageHandle,
    ImageSampling, ImageSource, InterpolationSpace, LeafDraft, NonNegativeScalar, OutputColorSpace,
    Paint, PathCommand, PathContour, PathData, PixelExtent, PixelRange, PositionedGlyph,
    PositiveScalar, ReadbackRequest, RoundedRect, RoundedShadow, RunGlyph, ShadowInterior, Stroke,
    StrokeCap, StrokeJoin, SweepDirection, TimingLabel, UnitInterval, VectorPoint, WorkingColor,
    WorkingImage, WorkingPixel,
};
use lavashell_draw_vulkan::VulkanDrawBackend;
use lavashell_enum_values::enum_with_values;
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_ids::{ExternalImageId, SurfaceKey};
use lavashell_vulkan::{BoundExternalImage, Device, ExternalEncoding};
use std::iter::successors;
use std::sync::Arc;

const SIDE: u32 = 48;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum TargetKind {
        Host,
        Render,
    }

    const ALL;
}

struct ExternalImage {
    id: ExternalImageId,
    name: String,
    crop: PixelRange,
    color: ExternalColor,
    bound: BoundExternalImage,
    host_pixels: ImageHandle,
}

fn external_images(device: &Arc<Device>) -> Result<Vec<ExternalImage>, VulkanTestFailure> {
    (ExternalEncoding::ALL.into_iter())
        .flat_map(|encoding| ExternalAlpha::ALL.map(|alpha| (encoding, alpha)))
        .map(|(encoding, alpha)| {
            let encoded = EncodedImage::sample_of(encoding)?;
            let mut host_pixels = WorkingImage::transparent(encoded.extent);
            host_pixels.fill(
                &encoded.extent.pixel_range(),
                WorkingPixel::new([0.3, 0.5, 0.7, 1.0])?,
            );
            Ok(ExternalImage {
                id: ExternalImageId::unique(),
                name: format!("external {encoding:?} image with {alpha:?} alpha"),
                crop: encoded.extent.pixel_range(),
                color: srgb_encoded(alpha),
                bound: encoded.bound(device)?,
                host_pixels: ImageHandle::new(Arc::new(host_pixels))
                    .ok_or(VulkanTestFailure::ImageIdsUsedUp)?,
            })
        })
        .collect()
}

struct Variant {
    name: String,
    drawing: Box<dyn Fn(&mut LeafDraft)>,
}

fn variant(name: impl Into<String>, drawing: impl Fn(&mut LeafDraft) + 'static) -> Variant {
    Variant {
        name: name.into(),
        drawing: Box::new(drawing),
    }
}

fn point(x: f64, y: f64) -> Result<VectorPoint, DrawError> {
    Ok(VectorPoint::new(x, y)?)
}

fn bulging_square(left: f64, top: f64, side: f64) -> Result<PathData, DrawError> {
    let corner = |x: f64, y: f64| point(left + x * side, top + y * side);
    Ok(PathData::from_contours(vec![PathContour::new(vec![
        PathCommand::MoveTo(corner(0.0, 0.0)?),
        PathCommand::LineTo(corner(1.0, 0.0)?),
        PathCommand::QuadTo(corner(1.2, 0.5)?, corner(1.0, 1.0)?),
        PathCommand::LineTo(corner(0.0, 1.0)?),
        PathCommand::Close,
    ])]))
}

struct BulgingSquareGlyphs;

impl GlyphMasks for BulgingSquareGlyphs {
    fn outline(&self, key: &GlyphMaskKey) -> Result<Option<PathData>, ErasedFailure> {
        let size = key.size.get();
        (bulging_square(0.0, -size, size))
            .map(Some)
            .map_err(ErasedFailure::of)
    }
}

fn gradient_kinds() -> Result<Vec<GradientKind>, DrawError> {
    let following = |kind: &GradientKind| -> Result<Option<GradientKind>, DrawError> {
        Ok(match kind {
            GradientKind::Linear { .. } => Some(GradientKind::Radial {
                center: point(24.0, 24.0)?,
                radius: PositiveScalar::new(18.0)?,
            }),
            GradientKind::Radial { .. } => Some(GradientKind::Sweep {
                center: point(24.0, 24.0)?,
                start_angle: FiniteScalar::new(0.3)?,
                span: PositiveScalar::new(4.0)?,
                direction: SweepDirection::Clockwise,
            }),
            GradientKind::Sweep { .. } => Some(GradientKind::TwoPointConical {
                start_center: point(14.0, 20.0)?,
                start_radius: NonNegativeScalar::new(2.0)?,
                end_center: point(30.0, 26.0)?,
                end_radius: NonNegativeScalar::new(16.0)?,
            }),
            GradientKind::TwoPointConical { .. } => None,
        })
    };
    let mut kinds = vec![GradientKind::Linear {
        start: point(4.0, 4.0)?,
        end: point(44.0, 40.0)?,
    }];
    while let Some(next) = kinds.last().map(following).transpose()?.flatten() {
        kinds.push(next);
    }
    Ok(kinds)
}

impl ExternalImage {
    fn source(&self, filter: ImageFilter) -> ImageSource {
        ImageSource::External {
            image: self.id.clone(),
            crop: self.crop.clone(),
            color: self.color,
            filter,
        }
    }
}

fn image_sources(pixels: &ImageHandle, external: &[ExternalImage]) -> Vec<(String, ImageSource)> {
    let decoded = ImageSampling::ALL.map(|sampling| {
        let source = ImageSource::Decoded {
            image: pixels.clone(),
            sampling,
        };
        (format!("{sampling:?} decoded image"), source)
    });
    let bound = (external.iter()).flat_map(|image| {
        ImageFilter::ALL.map(|filter| (format!("{filter:?} {}", image.name), image.source(filter)))
    });
    decoded.into_iter().chain(bound).collect()
}

struct VariantInputs {
    card: RoundedRect,
    hole: RoundedRect,
    path: Arc<PathData>,
    programs: Arc<ProgramsByInput>,
    gradients: Vec<Arc<GradientSpec>>,
    external: Vec<ExternalImage>,
    images: Vec<(String, Arc<ImageBrush>)>,
    face: GlyphFaceId,
}

impl VariantInputs {
    fn new(device: &Arc<Device>) -> Result<Self, VulkanTestFailure> {
        let stops = GradientStops::new(
            GradientStop::new(
                UnitInterval::new(0.0)?,
                WorkingColor::from_srgb_u8(250, 120, 60, 220),
            ),
            vec![GradientStop::new(
                UnitInterval::new(1.0)?,
                WorkingColor::from_srgb_u8(60, 170, 250, 160),
            )],
        )?;
        let gradients = (gradient_kinds()?.into_iter())
            .map(|kind| {
                let spec = GradientSpec::new(
                    kind,
                    stops.clone(),
                    GradientExtend::Clamp,
                    InterpolationSpace::LinearRec2020,
                );
                spec.map(Arc::new)
            })
            .collect::<Result<_, _>>()?;
        let mut pixels = WorkingImage::transparent(PixelExtent::new(4, 4)?);
        for (x, y) in pixels.extent().pixels() {
            let level = f64::from(x + y) / 6.0;
            *pixels.pixel_mut(x, y) = WorkingPixel::new([level, 0.4, 1.0 - level, 1.0])?;
        }
        let pixels = ImageHandle::new(Arc::new(pixels)).ok_or(VulkanTestFailure::ImageIdsUsedUp)?;
        let external = external_images(device)?;
        let images = (image_sources(&pixels, &external).into_iter())
            .map(|(source_name, image)| {
                let brush = ImageBrush {
                    image,
                    source: rect(0.0, 0.0, 4.0, 4.0)?,
                    destination: rect(6.0, 8.0, 40.0, 36.0)?,
                };
                Ok((source_name, Arc::new(brush)))
            })
            .collect::<Result<_, DrawError>>()?;
        Ok(Self {
            card: rounded([6.0, 8.0, 40.0, 36.0], 6.0)?,
            hole: rounded([14.0, 16.0, 30.0, 28.0], 3.0)?,
            path: Arc::new(bulging_square(8.0, 10.0, 26.0)?),
            programs: Arc::new(ProgramsByInput::new()?),
            gradients,
            external,
            images,
            face: GlyphFaceId::next().ok_or(VulkanTestFailure::FaceIdsUsedUp)?,
        })
    }

    fn brushes(&self) -> Vec<(String, Brush)> {
        let solid = Brush::Solid(WorkingColor::from_srgb_u8(90, 200, 120, 220));
        let gradients = (self.gradients.iter()).map(|spec| {
            let name = format!("{:?} gradient", spec.kind());
            (name, Brush::Gradient(Arc::clone(spec)))
        });
        std::iter::once(("solid".to_owned(), solid))
            .chain(gradients)
            .collect()
    }

    fn glyphs(&self, kind: GlyphMaskKind) -> Result<Arc<GlyphRun>, VulkanTestFailure> {
        let size = PositiveScalar::new(12.0)?;
        let glyphs = (0..3)
            .map(|glyph| {
                let x = 6.0 + f64::from(glyph) * 13.0;
                Ok(PositionedGlyph {
                    glyph: RunGlyph {
                        face: self.face,
                        glyph,
                        size,
                    },
                    origin: point(x, 30.0)?,
                    ink: rect(x - 4.0, 16.0, x + 12.0, 34.0)?,
                })
            })
            .collect::<Result<_, DrawError>>()?;
        let run = GlyphRun::new(
            glyphs,
            GlyphPositioning::QuarterPixel,
            kind,
            Arc::new(BulgingSquareGlyphs),
        )?;
        run.map(Arc::new).ok_or(VulkanTestFailure::NoGlyphs)
    }

    fn painted(
        &self,
        command: CommandKind,
        draw: impl Fn(&mut LeafDraft, Paint) + Clone + 'static,
    ) -> Vec<Variant> {
        (self.brushes().into_iter())
            .map(|(name, brush)| {
                let draw = draw.clone();
                let paint = Paint {
                    brush,
                    blend: BlendMode::SrcOver,
                };
                variant(format!("{command:?} with a {name} brush"), move |leaf| {
                    draw(leaf, paint.clone());
                })
            })
            .collect()
    }

    fn variants_of(&self, command: CommandKind) -> Result<Vec<Variant>, VulkanTestFailure> {
        let (card, hole) = (self.card, self.hole);
        let solid = Paint::solid(WorkingColor::from_srgb_u8(240, 90, 60, 200));
        Ok(match command {
            CommandKind::FillRoundedRect => {
                let mut variants = self.painted(command, move |leaf, paint| {
                    leaf.fill_rounded_rect(card, paint);
                });
                variants.extend(BlendMode::ALL.iter().map(|mode| {
                    let (below, blended) = (solid.clone(), solid.clone().with_blend(*mode));
                    variant(format!("{command:?} blending {mode:?}"), move |leaf| {
                        leaf.fill_rounded_rect(card, below.clone());
                        leaf.fill_rounded_rect(hole, blended.clone());
                    })
                }));
                variants
            }
            CommandKind::FillBand => self.painted(command, move |leaf, paint| {
                leaf.fill_band(card, hole, paint);
            }),
            CommandKind::FillPath => self.fills(command, &solid),
            CommandKind::StrokePath => self.strokes(command, &solid)?,
            CommandKind::RoundedShadow => (ShadowInterior::ALL.into_iter())
                .map(|interior| {
                    let shadow = RoundedShadow {
                        caster: card,
                        sigma: PositiveScalar::new(3.0)?,
                        color: WorkingColor::from_srgb_u8(0, 0, 0, 160),
                        interior,
                    };
                    Ok(variant(format!("{command:?} {interior:?}"), move |leaf| {
                        leaf.rounded_shadow(shadow);
                    }))
                })
                .collect::<Result<_, DrawError>>()?,
            CommandKind::DrawImage => (self.images.iter())
                .map(|(name, image)| {
                    let image = Arc::clone(image);
                    variant(format!("{command:?} of a {name}"), move |leaf| {
                        leaf.draw_image(ImageBrush::clone(&image));
                    })
                })
                .collect(),
            CommandKind::DrawGlyphs => {
                let run = self.glyphs(GlyphMaskKind::Grayscale)?;
                let mut variants = self.painted(command, move |leaf, paint| {
                    leaf.draw_glyphs(Arc::clone(&run), paint);
                });
                for kind in GlyphMaskKind::ALL {
                    let (run, paint) = (self.glyphs(kind)?, solid.clone());
                    variants.push(variant(format!("{command:?} {kind:?}"), move |leaf| {
                        leaf.draw_glyphs(Arc::clone(&run), paint.clone());
                    }));
                }
                variants
            }
            CommandKind::RunProgram => (ProgramInput::ALL.into_iter())
                .map(|input| {
                    let (programs, below) = (Arc::clone(&self.programs), solid.clone());
                    variant(format!("{command:?} reading {input:?}"), move |leaf| {
                        leaf.fill_rounded_rect(card, below.clone());
                        programs.run(leaf, hole, input);
                    })
                })
                .collect(),
            CommandKind::BackdropBlur => (BlurEdgeMode::ALL.into_iter())
                .map(|edge_mode| {
                    let blur = BackdropBlur {
                        region: hole,
                        sigma: PositiveScalar::new(2.0)?,
                        edge_mode,
                        tint: Some(WorkingColor::from_srgb_u8(255, 255, 255, 45)),
                    };
                    let below = solid.clone();
                    Ok(variant(format!("{command:?} {edge_mode:?}"), move |leaf| {
                        leaf.fill_rounded_rect(card, below.clone());
                        leaf.backdrop_blur(blur);
                    }))
                })
                .collect::<Result<_, DrawError>>()?,
            CommandKind::Clip => self.clips(command, &solid)?,
            CommandKind::Transform => {
                let turn = AffineTransform::translation(24.0, 2.0)?
                    .concat(AffineTransform::rotation(0.4)?)?;
                vec![variant(format!("{command:?}"), move |leaf| {
                    leaf.transformed(turn, |turned| turned.fill_rounded_rect(hole, solid.clone()));
                })]
            }
            CommandKind::Group => self.groups()?,
            CommandKind::Timed => self.timed()?,
            CommandKind::Discarded => self.discarded()?,
        })
    }

    fn fills(&self, command: CommandKind, solid: &Paint) -> Vec<Variant> {
        let filled = Arc::clone(&self.path);
        let mut variants = self.painted(command, move |leaf, paint| {
            leaf.fill_path(Arc::clone(&filled), FillRule::NonZero, paint);
        });
        variants.extend(FillRule::ALL.into_iter().map(|rule| {
            let (path, paint) = (Arc::clone(&self.path), solid.clone());
            variant(format!("{command:?} by {rule:?}"), move |leaf| {
                leaf.fill_path(Arc::clone(&path), rule, paint.clone());
            })
        }));
        variants
    }

    fn strokes(&self, command: CommandKind, solid: &Paint) -> Result<Vec<Variant>, DrawError> {
        let width = PositiveScalar::new(3.0)?;
        let round = Stroke {
            width,
            join: StrokeJoin::Round,
            cap: StrokeCap::Round,
        };
        let stroked = Arc::clone(&self.path);
        let mut variants = self.painted(command, move |leaf, paint| {
            leaf.stroke_path(Arc::clone(&stroked), round, paint);
        });
        let following = |join: &StrokeJoin| match join {
            StrokeJoin::Miter { .. } => Some(StrokeJoin::Round),
            StrokeJoin::Round => Some(StrokeJoin::Bevel),
            StrokeJoin::Bevel => None,
        };
        let miter = StrokeJoin::Miter {
            limit: PositiveScalar::new(4.0)?,
        };
        for join in successors(Some(miter), following) {
            variants.extend(StrokeCap::ALL.into_iter().map(|cap| {
                let (path, paint) = (Arc::clone(&self.path), solid.clone());
                let stroke = Stroke { width, join, cap };
                variant(
                    format!("{command:?} with {join:?} and {cap:?}"),
                    move |leaf| {
                        leaf.stroke_path(Arc::clone(&path), stroke, paint.clone());
                    },
                )
            }));
        }
        Ok(variants)
    }

    fn clips(&self, command: CommandKind, solid: &Paint) -> Result<Vec<Variant>, DrawError> {
        let following = |shape: &ClipShape| match shape {
            ClipShape::Rect(_) => Some(ClipShape::RoundedRect(self.hole)),
            ClipShape::RoundedRect(_) => Some(ClipShape::Path {
                path: Arc::clone(&self.path),
                rule: FillRule::EvenOdd,
            }),
            ClipShape::Path { .. } => None,
        };
        let first = ClipShape::Rect(rect(10.0, 12.0, 30.0, 26.0)?);
        let card = self.card;
        Ok((successors(Some(first), following))
            .flat_map(|shape| {
                ClipSide::ALL.map(|side| Clip {
                    shape: shape.clone(),
                    side,
                })
            })
            .map(|clip| {
                let paint = solid.clone();
                let name = format!("{command:?} {:?} {:?}", clip.side, clip.shape);
                variant(name, move |leaf| {
                    leaf.clipped(clip.clone(), |clipped| {
                        clipped.fill_rounded_rect(card, paint.clone());
                    });
                })
            })
            .collect())
    }

    fn timed(&self) -> Result<Vec<Variant>, DrawError> {
        let (card, hole) = (self.card, self.hole);
        let solid = Paint::solid(WorkingColor::from_srgb_u8(240, 90, 60, 200));
        let fade = Group::with_opacity(UnitInterval::new(0.6)?);
        Ok(vec![variant("Timed passes around a group", move |leaf| {
            leaf.fill_rounded_rect(card, solid.clone());
            leaf.timed(TimingLabel::numbered(1), |timed| {
                timed.timed(TimingLabel::numbered(2), |faded| {
                    faded.grouped(fade.clone(), |grouped| {
                        grouped.fill_rounded_rect(hole, solid.clone());
                    });
                });
                timed.fill_rounded_rect(hole, solid.clone());
            });
        })])
    }

    fn discarded(&self) -> Result<Vec<Variant>, DrawError> {
        let (card, hole) = (self.card, self.hole);
        let paint = Paint::solid(WorkingColor::from_srgb_u8(90, 200, 240, 200));
        let frost = BackdropBlur {
            region: hole,
            sigma: PositiveScalar::new(2.0)?,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        };
        let fade = Group::with_opacity(UnitInterval::new(0.6)?);
        let drawing = {
            let paint = paint.clone();
            variant("Discarded fill", move |leaf| {
                leaf.fill_rounded_rect(card, paint.clone());
                leaf.discarded(|scratch| scratch.fill_rounded_rect(hole, paint.clone()));
            })
        };
        let reading = {
            let paint = paint.clone();
            variant("Discarded backdrop blur", move |leaf| {
                leaf.fill_rounded_rect(card, paint.clone());
                leaf.discarded(|scratch| {
                    scratch.fill_rounded_rect(hole, paint.clone());
                    scratch.backdrop_blur(frost);
                });
            })
        };
        let reading_through_a_fade = variant(
            "Discarded backdrop blur inside a fade starting from below",
            move |leaf| {
                leaf.fill_rounded_rect(card, paint.clone());
                leaf.grouped(fade.clone(), |faded| {
                    faded.backdrop_blur(frost);
                    faded.discarded(|scratch| scratch.backdrop_blur(frost));
                });
            },
        );
        Ok(vec![drawing, reading, reading_through_a_fade])
    }

    fn groups(&self) -> Result<Vec<Variant>, DrawError> {
        let (card, hole) = (self.card, self.hole);
        let fade = Group::with_opacity(UnitInterval::new(0.6)?);
        let frost = BackdropBlur {
            region: hole,
            sigma: PositiveScalar::new(2.0)?,
            edge_mode: BlurEdgeMode::Clamp,
            tint: None,
        };
        let paint = Paint::solid(WorkingColor::from_srgb_u8(250, 240, 90, 200));
        let starts = GroupLayer::ALL.map(|layer| {
            let (group, paint) = (fade.clone(), paint.clone());
            variant(format!("Group starting {layer:?}"), move |leaf| {
                leaf.fill_rounded_rect(card, paint.clone());
                leaf.grouped(group.clone(), |faded| match layer {
                    GroupLayer::Isolated => faded.fill_rounded_rect(hole, paint.clone()),
                    GroupLayer::StartsFromBelow => faded.backdrop_blur(frost),
                });
            })
        });
        let blending = BlendMode::ALL.iter().map(|blend| Group {
            blend: *blend,
            ..fade.clone()
        });
        let blurred = Group {
            blur: Some(PositiveScalar::new(1.5)?),
            ..fade.clone()
        };
        let filtered = Group {
            program: Some(dimmed_layer()),
            ..fade.clone()
        };
        let shaped = (blending.chain([blurred, filtered])).map(|group| {
            let paint = paint.clone();
            let name = format!(
                "Group blending {:?}, blurred by {:?}, filtered by {:?}",
                group.blend,
                group.blur,
                group.program.as_ref().map(|call| call.call().program())
            );
            variant(name, move |leaf| {
                leaf.grouped(group.clone(), |grouped| {
                    grouped.fill_rounded_rect(card, paint.clone());
                    grouped.fill_rounded_rect(hole, paint.clone());
                });
            })
        });
        Ok(starts.into_iter().chain(shaped).collect())
    }
}

fn failure_on<Target>(
    test_device: &mut TestDevice,
    target: &mut Target,
    plan: &ExecutionPlan,
    key: &SurfaceKey,
) -> Option<DrawError>
where
    VulkanDrawBackend: CanvasBackend<Target>,
{
    let backend = &mut test_device.backend;
    let drawn = backend.execute_plan(target, plan, ReadbackRequest::None);
    CanvasBackend::<Target>::retire(backend, key);
    drawn.err()
}

fn failure_of(
    test_device: &mut TestDevice,
    inputs: &VariantInputs,
    variant: &Variant,
    kind: TargetKind,
) -> Result<Option<DrawError>, VulkanTestFailure> {
    let extent = PixelExtent::new(SIDE, SIDE)?;
    let mut session = FrameSession::default();
    let scene = record(&mut session, extent, |draft| {
        draft.draw(|leaf| (variant.drawing)(leaf));
    });
    let plan = FramePlanner::default().plan(scene)?;
    match kind {
        TargetKind::Host => {
            let mut target = HostTarget::new(extent, OutputColorSpace::SrgbRgba8);
            for image in &inputs.external {
                target
                    .external_mut()
                    .bind(image.id.clone(), image.host_pixels.clone());
            }
            let key = target.key().clone();
            Ok(failure_on(test_device, &mut target, &plan, &key))
        }
        TargetKind::Render => {
            let mut target =
                held_render_target(&test_device.device, extent, WORKING_OUTPUT, [0.0; 4])?;
            for image in &inputs.external {
                target.bind_external(image.id.clone(), image.bound.clone());
            }
            let key = target.key().clone();
            Ok(failure_on(test_device, &mut target, &plan, &key))
        }
    }
}

#[test]
fn vulkan_draws_every_command_in_every_variant_on_every_target() -> Result<(), VulkanTestFailure> {
    let failed = with_test_device(|test_device| {
        let inputs = VariantInputs::new(&test_device.device)?;
        let mut failed = Vec::new();
        for command in CommandKind::ALL {
            for variant in inputs.variants_of(command)? {
                for kind in TargetKind::ALL {
                    if let Some(failure) = failure_of(test_device, &inputs, &variant, kind)? {
                        failed.push(format!(
                            "{} on a {kind:?} target failed: {failure}",
                            variant.name
                        ));
                    }
                }
            }
        }
        Ok(failed)
    })?;
    assert!(
        failed.is_empty(),
        "the Vulkan backend failed:\n{}",
        failed.join("\n")
    );
    Ok(())
}
