// SPDX-License-Identifier: GPL-3.0-only
use super::{BridgeError, Recording, working_color};
use crate::text::{DestinationOpacity, PlacedRun, RunRequest, WeightRendering};
use lavashell_core::prelude::{Dp, Rect, TextStyle};
use lavashell_draw::{
    AffineTransform, BlendMode, Group, LeafDraft, Paint, PositiveScalar, UnitInterval,
};
use lavashell_draw_text::{ParagraphGlyphs, TextError};
use std::sync::Arc;

pub(super) fn record(
    recording: &Recording<'_>,
    text: &str,
    rect: Rect,
    style: &TextStyle<Dp>,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    record_faces(recording, rect, style, leaf, |style, request| {
        recording.text().run(text, style, request)
    })
}

pub(super) fn record_faces(
    recording: &Recording<'_>,
    rect: Rect,
    style: &TextStyle<Dp>,
    leaf: &mut LeafDraft,
    run: impl Fn(&TextStyle<Dp>, RunRequest) -> Result<Option<PlacedRun>, TextError>,
) -> Result<(), BridgeError> {
    match recording.text().rendering_showing_weight(style) {
        WeightRendering::OneFace => {
            let Some(request) = run_request(recording, rect, recording.below())? else {
                return Ok(());
            };
            draw(recording, run(style, request)?, style, leaf)
        }
        WeightRendering::TwoFaces(faces) => {
            let Some(request) = run_request(recording, rect, DestinationOpacity::MaybeTranslucent)?
            else {
                return Ok(());
            };
            let shown = Group::with_opacity(UnitInterval::new(style.color.alpha())?);
            let mut recorded = Ok(());
            leaf.grouped(shown, |text| {
                recorded = (faces.iter().zip([BlendMode::SrcOver, BlendMode::Plus])).try_for_each(
                    |(face, blend)| {
                        let weighted = face.opaque_style(style);
                        let placed = run(&weighted, request)?;
                        let share = Group {
                            blend,
                            ..Group::with_opacity(UnitInterval::new(face.share_of_coverage)?)
                        };
                        let mut drawn = Ok(());
                        text.grouped(share, |layer| {
                            drawn = draw(recording, placed, &weighted, layer);
                        });
                        drawn
                    },
                );
            });
            recorded
        }
    }
}

fn run_request(
    recording: &Recording<'_>,
    rect: Rect,
    below: DestinationOpacity,
) -> Result<Option<RunRequest>, BridgeError> {
    let pixels_per_dp = recording.target().pixels_per_dp;
    let shown = (pixels_per_dp > 0.0).then(|| PositiveScalar::new(pixels_per_dp));
    let configuration = recording.text().configuration();
    Ok(shown.transpose()?.map(|pixels_per_dp| RunRequest {
        surface: recording.surface(),
        rect,
        pixels_per_dp,
        kind: configuration.mask_kind(below),
        positioning: configuration.rendering.positioning,
    }))
}

fn draw(
    recording: &Recording<'_>,
    placed: Option<PlacedRun>,
    style: &TextStyle<Dp>,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    let Some(PlacedRun {
        glyphs:
            ParagraphGlyphs {
                run,
                colored,
                bitmaps,
                failed,
            },
        origin: [x, y],
        pixels_per_dp,
    }) = placed
    else {
        return Ok(());
    };
    for failure in failed {
        recording.leave_out(&BridgeError::Text(failure));
    }
    let device_pixel = 1.0 / pixels_per_dp.get();
    let to_dp = AffineTransform::translation(x.get(), y.get())?
        .concat(AffineTransform::scale(device_pixel, device_pixel)?)?;
    let color = working_color(style.color)?;
    let mut recorded = Ok(());
    leaf.transformed(to_dp, |placed| {
        if let Some(run) = run {
            placed.draw_glyphs(Arc::new(run), Paint::solid(color));
        }
        for brush in bitmaps {
            placed.draw_image(brush);
        }
        recorded = (colored.iter()).try_for_each(|drawing| drawing.record(color, placed));
    });
    Ok(recorded?)
}
