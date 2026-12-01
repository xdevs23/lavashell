// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_foreign::{ForeignPresentation, IMPORTED_COLOR};
use crate::vulkan::{ForeignImporter, RGBA_USAGE};
use ash::vk;
use lavashell_core::prelude::{PixelSize, Point, StreamId, StreamImage};
use lavashell_core::scene::tree::{Change, Content, Node, Packet, SceneNodeId};
use lavashell_draw::{
    CanvasBackend, HostTarget, ImageHandle, OutputColorSpace, PixelExtent, PixelRange, WorkingColor,
};
use lavashell_draw_reference::{ReferenceBackend, ReferencePrecision, WriteCounts};
use lavashell_enum_values::enum_with_values;
use lavashell_renderer::test_scenes::insert;
use lavashell_renderer::{
    BoundImport, FrameRequest, Sampling, SurfaceContents as PlannedContents, SurfacePaint,
};
use lavashell_vulkan::{
    Commands, Image, ImageDescription, ImageState, OpaqueFdForeignMemory, QueueFamily,
};
use std::rc::Rc;

const STREAM_FRAME: PixelSize = PixelSize {
    width: 16,
    height: 12,
};

const STREAM_AREA: Rect = Rect::new(Dp::new(8.0), Dp::new(6.0), Dp::new(16.0), Dp::new(12.0));

const MARKED_CORNER: Rect = Rect::new(Dp::new(32.0), Dp::new(22.0), Dp::new(8.0), Dp::new(8.0));

const STREAM_LEAF: u64 = 2;

const MARKER_LEAF: u64 = 3;

const RED: [u8; 4] = [255, 0, 0, 255];

const BLUE: [u8; 4] = [0, 0, 255, 255];

struct BoundStreams {
    importer: ForeignImporter,
    frames: StreamFrames,
    imports: Vec<BoundImport<ForeignImport>>,
}

impl StreamBackend for BoundStreams {
    type Gpu = VulkanRenderer;
    type Import = ForeignImport;
    type Error = Error;

    fn draw<T>(
        &mut self,
        gpu: &mut Self::Gpu,
        painter: &mut Painter,
        _: Presented<'_>,
        draw: impl FnOnce(FrameDevice<'_, Self::Gpu, Self::Import>) -> T,
    ) -> (T, Result<(), Error>) {
        let imports = (self.imports.iter())
            .map(|bound| BoundImport {
                image: bound.image.clone(),
                import: Rc::clone(&bound.import),
            })
            .collect();
        let device = FrameDevice {
            gpu,
            painter,
            streams: &self.frames,
            imports,
        };
        (draw(device), Ok(()))
    }
}

impl RendererStreams for BoundStreams {
    type Carried = ();

    fn take_streams(&mut self) {}

    fn adopt_streams(&mut self, (): ()) {}
}

struct CaptureOnRequest {
    request: ReadbackRequest,
    working: Option<WorkingImage>,
}

impl SurfaceControl for CaptureOnRequest {
    type Error = Infallible;
    type Message = Infallible;

    fn receive(&mut self, message: Infallible) {
        match message {}
    }

    fn readback(&self) -> ReadbackRequest {
        self.request
    }

    fn painted(&mut self, _: &PresentFrame, pixels: &ReadbackPixels) -> Result<(), Infallible> {
        self.working = pixels.working().cloned();
        Ok(())
    }
}

type StreamState = RendererState<CaptureOnRequest, BoundStreams>;

fn stream_state() -> Result<StreamState, TestError> {
    let presentation = ForeignPresentation(HeadlessPresentation::with_surfaces());
    let mut state =
        RendererState::with_streams(&presentation, &registered(), &setup(), None, |gpu| {
            Ok(BoundStreams {
                importer: gpu.foreign_importer::<OpaqueFdForeignMemory>()?,
                frames: StreamFrames::default(),
                imports: Vec::new(),
            })
        })?;
    state.attach(Attach {
        surface: SURFACE,
        window: Arc::new(HeadlessWindow),
        alpha: SurfaceAlpha::Opaque,
        output: OutputRequest::default(),
        hdr_metadata: None,
        control: CaptureOnRequest {
            request: ReadbackRequest::None,
            working: None,
        },
    })?;
    Ok(state)
}

fn filled_import(state: &StreamState, color: [u8; 4]) -> Result<ForeignImport, TestError> {
    let device = state.gpu.device();
    let description = ImageDescription {
        format: vk::Format::R8G8B8A8_UNORM,
        extent: vk::Extent2D {
            width: STREAM_FRAME.width,
            height: STREAM_FRAME.height,
        },
        usage: RGBA_USAGE,
    };
    let produced = Image::exportable(device, &description)?;
    let stored = vk::ClearColorValue {
        float32: color.map(|code| f32::from(code) / f32::from(u8::MAX)),
    };
    let mut recording = Commands::new(device)?.record()?;
    recording.discard(&produced, vk::ImageLayout::TRANSFER_DST_OPTIMAL)?;
    recording.clear(&produced, stored)?;
    let handed_over = ImageState::new(vk::ImageLayout::GENERAL, QueueFamily::Foreign);
    recording.transition(&produced, handed_over)?;
    drop(recording.finish()?.submit()?.reclaim()?);
    let importer = &state.streams.importer;
    match importer.sampling(produced.export_as_foreign()?) {
        Sampling::Sampled(sampled) => Ok(importer.import(&sampled)?),
        Sampling::Rejected(rejection) => Err(TestError::Rejected(rejection)),
    }
}

fn stream_image(stream: &StreamId, generation: u64) -> StreamImage {
    StreamImage {
        stream: stream.clone(),
        generation,
        size: STREAM_FRAME,
    }
}

fn stream_extent() -> Result<PixelExtent, TestError> {
    Ok(PixelExtent::new(STREAM_FRAME.width, STREAM_FRAME.height)?)
}

fn stream_crop() -> Result<PixelRange, TestError> {
    Ok(stream_extent()?.pixel_range())
}

fn bind(
    state: &mut StreamState,
    image: &StreamImage,
    import: ForeignImport,
) -> Result<(), TestError> {
    let streams = &mut state.streams;
    let id = streams.frames.bind(image, stream_crop()?, import.color());
    streams.imports = vec![BoundImport {
        image: id,
        import: Rc::new(import),
    }];
    Ok(())
}

fn leaf(commands: impl Into<Arc<[DrawCommand]>>) -> Result<Node, TestError> {
    Ok(Node::Leaf(Content::Packet(Packet::new(commands.into())?)))
}

fn stream_leaf(image: StreamImage) -> Result<Node, TestError> {
    leaf([DrawCommand::StreamImage {
        image,
        destination: STREAM_AREA,
        frame: Rect::from_size(STREAM_AREA.size()),
    }])
}

fn scene_with_stream(image: StreamImage) -> Result<SceneTree, TestError> {
    let background = DrawCommand::Fill {
        shape: Rect::from_size(viewport().size).into(),
        brush: Brush::Solid(Color::WHITE),
    };
    let mut tree = SceneTree::default();
    let changes = [
        insert(1, None, 0, leaf([background])?),
        insert(STREAM_LEAF, None, 1, stream_leaf(image)?),
    ];
    for change in changes {
        tree.apply_change(SceneTree::ROOT, change)?;
    }
    Ok(tree)
}

fn mark_corner(tree: &mut SceneTree) -> Result<(), TestError> {
    let marker = DrawCommand::Fill {
        shape: MARKED_CORNER.into(),
        brush: Brush::Solid(Color::rgb(0x0000_0000)),
    };
    tree.apply_change(
        SceneTree::ROOT,
        insert(MARKER_LEAF, None, 2, leaf([marker])?),
    )?;
    Ok(())
}

fn drawn(
    state: &mut StreamState,
    sequence: u64,
    tree: &SceneTree,
    request: ReadbackRequest,
) -> Result<Drawn, TestError> {
    let control = (state.control_mut(SURFACE)).ok_or(TestError::Missing("the surface control"))?;
    control.request = request;
    let surface_state = SurfaceState::default();
    Ok(state.draw(SURFACE, frame(sequence, &surface_state), &tree.snapshot())?)
}

fn captured(state: &mut StreamState) -> Result<WorkingImage, TestError> {
    (state.control_mut(SURFACE))
        .and_then(|control| control.working.take())
        .ok_or(TestError::Missing("the working pixels of the drawn frame"))
}

struct ReferenceFrame {
    working: WorkingImage,
    writes: WriteCounts,
}

fn reference_frame(
    tree: &SceneTree,
    image: &StreamImage,
    [r, g, b, a]: [u8; 4],
) -> Result<ReferenceFrame, TestError> {
    let registered = registered();
    let mut painter = setup().painter(&registered)?;
    let mut frames = StreamFrames::default();
    let crop = stream_crop()?;
    let external = frames.bind(image, crop.clone(), IMPORTED_COLOR);
    let mut pixels = WorkingImage::transparent(stream_extent()?);
    pixels.fill(
        &crop,
        WorkingColor::from_srgb_u8(r, g, b, a).to_premultiplied(),
    );
    let snapshot = tree.snapshot();
    let surface_state = SurfaceState::default();
    let request = FrameRequest {
        surface: SURFACE,
        scaled_viewport: frame(1, &surface_state).scaled_viewport,
        time: FrameTime::default(),
        snapshot: &snapshot,
        scene: None,
        streams: &frames,
    };
    let mut paint = SurfacePaint::new(DamageMode::Whole, None);
    let plan = painter.plan_frame(&mut paint, request, || {
        Ok::<_, Infallible>(PlannedContents::Outdated)
    })?;
    let mut target = HostTarget::new(plan.extent(), OutputColorSpace::WorkingRgba16F);
    let handle = ImageHandle::new(Arc::new(pixels)).ok_or(TestError::Missing("an image id"))?;
    target.external_mut().bind(external, handle);
    let completed = ReferenceBackend::new(ReferencePrecision::WorkingRgba16F).execute_plan(
        &mut target,
        plan,
        ReadbackRequest::WorkingPixels,
    )?;
    let working = (completed.readback.working().cloned()).ok_or(TestError::Missing(
        "the working pixels of the reference frame",
    ))?;
    Ok(ReferenceFrame {
        working,
        writes: WriteCounts::of(plan)?,
    })
}

fn pixels_beyond_the_reference(
    drawn: &WorkingImage,
    reference: &ReferenceFrame,
) -> Vec<(u32, u32)> {
    (drawn.extent().pixels())
        .filter(|&(x, y)| {
            let writes = f64::from(reference.writes.at(x, y));
            (drawn.pixel(x, y).channels().into_iter())
                .zip(reference.working.pixel(x, y).channels())
                .any(|(drawn, reference)| {
                    (drawn - reference).abs()
                        > WORKING_STEP_PER_WRITE * writes * reference.abs().max(1.0)
                })
        })
        .collect()
}

fn pixel_center_inside(area: Rect, x: u32, y: u32) -> bool {
    let center = |pixel: u32| viewport().pixel() * (f64::from(pixel) + 0.5);
    area.contains(Point::new(center(x), center(y)))
}

fn inside_stream_area(x: u32, y: u32) -> bool {
    pixel_center_inside(STREAM_AREA, x, y)
}

#[test]
fn an_imported_foreign_buffer_draws_through_the_presenter_like_the_reference()
-> Result<(), TestError> {
    let mut state = stream_state()?;
    let image = stream_image(&StreamId::default(), 1);
    let red = filled_import(&state, RED)?;
    bind(&mut state, &image, red)?;
    let tree = scene_with_stream(image.clone())?;
    let drawn = drawn(&mut state, 1, &tree, ReadbackRequest::WorkingPixels)?;
    assert_eq!(drawn.outcome, FrameOutcome::Shown);
    assert_eq!(drawn.draw_failures.total(), 0, "{:?}", drawn.draw_failures);
    let working = captured(&mut state)?;
    let beyond = pixels_beyond_the_reference(&working, &reference_frame(&tree, &image, RED)?);
    assert!(beyond.is_empty(), "{beyond:?}");
    Ok(())
}

enum_with_values! {
    #[derive(Clone, Copy, Debug)]
    enum Unbinding {
        Rebind,
        Retire,
    }

    const ALL;
}

#[test]
fn an_import_bound_into_a_frame_in_flight_outlives_a_rebind_or_retire_and_keeps_its_reads()
-> Result<(), TestError> {
    for unbinding in Unbinding::ALL {
        let mut state = stream_state()?;
        let stream = StreamId::default();
        let first = stream_image(&stream, 1);
        let red = filled_import(&state, RED)?;
        let read_by_the_frame = Arc::downgrade(red.bound().image().image());
        bind(&mut state, &first, red)?;
        let mut tree = scene_with_stream(first.clone())?;
        let in_flight = drawn(&mut state, 1, &tree, ReadbackRequest::None)?;
        assert_eq!(in_flight.outcome, FrameOutcome::Shown);
        match unbinding {
            Unbinding::Rebind => {
                let blue = filled_import(&state, BLUE)?;
                bind(&mut state, &stream_image(&stream, 2), blue)?;
            }
            Unbinding::Retire => {
                state.streams.frames.retire(&stream);
                state.streams.imports.clear();
            }
        }
        assert!(
            read_by_the_frame.upgrade().is_some(),
            "the image read by the frame in flight was freed by the {unbinding:?}"
        );
        mark_corner(&mut tree)?;
        let next = drawn(&mut state, 2, &tree, ReadbackRequest::WorkingPixels)?;
        assert_eq!(next.outcome, FrameOutcome::Shown);
        let working = captured(&mut state)?;
        let beyond = pixels_beyond_the_reference(&working, &reference_frame(&tree, &first, RED)?);
        assert!(beyond.is_empty(), "after a {unbinding:?}: {beyond:?}");
    }
    Ok(())
}

#[test]
fn a_rebound_stream_frame_repaints_its_area_and_leaves_the_rest() -> Result<(), TestError> {
    let mut state = stream_state()?;
    let stream = StreamId::default();
    let first = stream_image(&stream, 1);
    let red = filled_import(&state, RED)?;
    bind(&mut state, &first, red)?;
    let mut tree = scene_with_stream(first)?;
    let shown_first = drawn(&mut state, 1, &tree, ReadbackRequest::WorkingPixels)?;
    let first_working = captured(&mut state)?;
    let second = stream_image(&stream, 2);
    let blue = filled_import(&state, BLUE)?;
    bind(&mut state, &second, blue)?;
    let rebound = Change::SetContent {
        id: SceneNodeId(STREAM_LEAF),
        content: Content::Packet(Packet::new(
            [DrawCommand::StreamImage {
                image: second.clone(),
                destination: STREAM_AREA,
                frame: Rect::from_size(STREAM_AREA.size()),
            }]
            .into(),
        )?),
    };
    tree.apply_change(SceneTree::ROOT, rebound)?;
    let shown_second = drawn(&mut state, 2, &tree, ReadbackRequest::WorkingPixels)?;
    let second_working = captured(&mut state)?;
    let beyond =
        pixels_beyond_the_reference(&second_working, &reference_frame(&tree, &second, BLUE)?);
    assert!(beyond.is_empty(), "{beyond:?}");
    let repainted = shown_second.stats.damaged_pixels - shown_first.stats.damaged_pixels;
    let changed_leaf_damage = STREAM_AREA.outset(viewport().pixel());
    let covered = (second_working.extent().pixels())
        .filter(|&(x, y)| pixel_center_inside(changed_leaf_damage, x, y))
        .count();
    assert_eq!(repainted, u64::try_from(covered)?);
    let changed_outside: Vec<_> = (second_working.extent().pixels())
        .filter(|&(x, y)| !inside_stream_area(x, y))
        .filter(|&(x, y)| second_working.pixel(x, y) != first_working.pixel(x, y))
        .collect();
    assert!(changed_outside.is_empty(), "{changed_outside:?}");
    Ok(())
}
