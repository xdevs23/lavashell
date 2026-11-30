// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::vulkan::{ExternalImage, PendingScene};
use ash::vk;
use lavashell_core::prelude::PixelSize;
use lavashell_draw::{WorkingColor, WorkingImage};
use lavashell_vulkan::{Commands, ExternalRelease, Image, ImageDescription, ReleaseLender};

struct ProducerGone;

impl ReleaseLender for ProducerGone {
    fn take_back(&self, _freed_as_no_producer_takes_it: ExternalRelease) {}
}

const SURFACE_BUFFER: PixelSize = PixelSize {
    width: WIDTH,
    height: HEIGHT,
};

#[derive(Clone, Copy)]
struct RedScenes {
    alpha: f32,
    buffer: PixelSize,
    generation: u64,
}

fn red_scene(alpha: f32, buffer: PixelSize) -> Result<ExternalImage, Error> {
    let producer = VulkanRenderer::headless()?;
    let description = ImageDescription {
        format: vk::Format::R8G8B8A8_SRGB,
        extent: vk::Extent2D {
            width: buffer.width,
            height: buffer.height,
        },
        usage: vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
    };
    let red = vk::ClearColorValue {
        float32: [1.0, 0.0, 0.0, alpha],
    };
    let source = Image::exportable(producer.device(), &description).map_err(Error::ImportScene)?;
    let mut recording = (Commands::new(producer.device()))
        .and_then(Commands::record)
        .map_err(Error::ImportScene)?;
    (recording.discard(&source, vk::ImageLayout::TRANSFER_DST_OPTIMAL))
        .and_then(|()| recording.clear(&source, red))
        .map_err(Error::ImportScene)?;
    ExternalImage::release(recording, source, Arc::new(ProducerGone))
}

impl SceneSource for RedScenes {
    fn next_deadline(&self) -> Duration {
        Duration::ZERO
    }

    fn produce(
        &mut self,
        gpu: &mut VulkanRenderer,
        now: Duration,
        _: ScaledViewport,
    ) -> Result<Option<PendingScene>, Error> {
        self.generation += 1;
        gpu.import_scene(red_scene(self.alpha, self.buffer)?, self.generation, now)
            .map(Some)
    }
}

type ReportedFrames = Vec<(FrameOutcome, Option<u64>)>;

fn drawn_over_red_scenes(
    alpha: f32,
    buffer: PixelSize,
    snapshot: &SceneSnapshot,
) -> Result<(ReportedFrames, WorkingImage), TestError> {
    let red_scenes = RedScenes {
        alpha,
        buffer,
        generation: 0,
    };
    let scenes: SceneSetup = Box::new(move || Box::new(red_scenes));
    let mut state: RendererState<WorkingCapture> = RendererState::with_streams(
        &HeadlessPresentation::with_surfaces(),
        &registered(),
        &setup(),
        Some(&scenes),
        |_| Ok(NoStreams::default()),
    )
    .map_err(StartError::into_state)?;
    state.attach(Attach {
        surface: SURFACE,
        window: Arc::new(HeadlessWindow),
        alpha: SurfaceAlpha::Opaque,
        output: OutputRequest::default(),
        hdr_metadata: None,
        control: WorkingCapture::default(),
    })?;
    let surface_state = SurfaceState::default();
    let scale = PixelScale::filling(viewport(), buffer)?;
    let reported: ReportedFrames = (1..=3)
        .map(|sequence| {
            let square = frame(sequence, &surface_state);
            let scaled = PresentFrame {
                scaled_viewport: ScaledViewport {
                    scale,
                    ..square.scaled_viewport
                },
                ..square
            };
            let drawn = state.draw(SURFACE, scaled, snapshot)?;
            Ok((drawn.outcome, drawn.scene_generation))
        })
        .collect::<Result<_, TestError>>()?;
    let working = (state.retire(SURFACE))
        .and_then(|capture| capture.working)
        .ok_or(TestError::Missing("the working pixels of the drawn frame"))?;
    Ok((reported, working))
}

#[test]
fn the_held_scene_image_draws_and_its_generation_is_reported() -> Result<(), TestError> {
    let (reported, working) = drawn_over_red_scenes(1.0, SURFACE_BUFFER, &scene()?)?;
    assert!(
        (reported.iter()).all(|(outcome, _)| *outcome == FrameOutcome::Shown),
        "{reported:?}"
    );
    let shown_scenes: Vec<_> = reported.iter().filter_map(|(_, scene)| *scene).collect();
    assert!(!shown_scenes.is_empty(), "{reported:?}");
    assert!(shown_scenes.is_sorted(), "{reported:?}");
    let not_red = pixels_beside_the_white_square_that_are_not_red(&working);
    assert!(not_red.is_empty(), "{not_red:?}");
    Ok(())
}

#[test]
fn a_scene_image_draws_opaque_whatever_alpha_its_producer_wrote() -> Result<(), TestError> {
    let (_reported_scenes_not_checked_here, working) =
        drawn_over_red_scenes(0.5, SURFACE_BUFFER, &scene()?)?;
    let not_red = pixels_beside_the_white_square_that_are_not_red(&working);
    assert!(not_red.is_empty(), "{not_red:?}");
    Ok(())
}

#[test]
fn a_scene_image_fills_a_target_drawn_at_a_wide_scale() -> Result<(), TestError> {
    let wide = PixelSize {
        width: 64,
        height: HEIGHT,
    };
    let (_reported_scenes_not_checked_here, working) =
        drawn_over_red_scenes(1.0, wide, &SceneTree::default().snapshot())?;
    let red = WorkingColor::from_srgb_u8(u8::MAX, 0, 0, u8::MAX).to_premultiplied();
    let not_red = pixels_unlike(&working, red, |_, _| true);
    assert_eq!(working.extent().width(), wide.width);
    assert!(not_red.is_empty(), "{not_red:?}");
    Ok(())
}

fn pixels_beside_the_white_square_that_are_not_red(working: &WorkingImage) -> Vec<(u32, u32)> {
    let red = WorkingColor::from_srgb_u8(u8::MAX, 0, 0, u8::MAX).to_premultiplied();
    pixels_unlike(working, red, |x, y| {
        x >= WHITE_SQUARE_SIDE || y >= WHITE_SQUARE_SIDE
    })
}
