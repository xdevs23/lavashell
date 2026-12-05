// SPDX-License-Identifier: GPL-3.0-only
use super::captured_frames::capturing;
use super::*;
use lavashell_core::prelude::PixelSize;
use lavashell_draw::{PixelExtent, WorkingColor};

const WIDE_BUFFER: PixelSize = PixelSize {
    width: 64,
    height: HEIGHT,
};

#[test]
fn a_frame_at_a_non_square_scale_fills_exactly_the_scaled_buffer() -> Result<(), TestError> {
    let mut state: RendererState<NoControl> = RendererState::new(
        &HeadlessPresentation::with_surfaces(),
        &registered(),
        &setup(),
    )?;
    let captured = capturing(&mut state, &registered())?;
    state.attach(Attach {
        surface: surface()?,
        window: Arc::new(HeadlessWindow),
        alpha: SurfaceAlpha::Opaque,
        output: OutputRequest::default(),
        hdr_metadata: None,
        control: NoControl,
    })?;
    let surface_state = SurfaceState::default();
    let square = frame(1, &surface_state);
    let wide = ScaledViewport {
        scale: PixelScale::filling(square.scaled_viewport.viewport, WIDE_BUFFER)?,
        ..square.scaled_viewport
    };
    let background = DrawCommand::Fill {
        shape: Rect::from_size(wide.viewport.size).into(),
        brush: Brush::Solid(Color::WHITE),
    };
    let snapshot = tree_with_leaf([background])?.snapshot();
    let wide_frame = PresentFrame {
        scaled_viewport: wide,
        ..square
    };

    let drawn = state.draw(surface()?, wide_frame, &snapshot)?;
    let working = captured.last()?;

    assert_eq!(drawn.outcome, FrameOutcome::Shown);
    assert_eq!(state.contents(surface()?, wide)?, SurfaceContents::Current);
    let square_scale = ScaledViewport {
        scale: PixelScale::SQUARE,
        ..wide
    };
    assert_eq!(
        state.contents(surface()?, square_scale)?,
        SurfaceContents::Outdated
    );
    let wide_extent = PixelExtent::new(WIDE_BUFFER.width, WIDE_BUFFER.height)?;
    assert_eq!(working.extent(), wide_extent);
    let white = WorkingColor::from_srgb_u8(u8::MAX, u8::MAX, u8::MAX, u8::MAX).to_premultiplied();
    let not_white = pixels_unlike(&working, white, |_, _| true);
    assert!(not_white.is_empty(), "{not_white:?}");
    Ok(())
}
