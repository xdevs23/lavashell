// SPDX-License-Identifier: GPL-3.0-only
pub(crate) mod backdrop;
mod blend;
mod brush;
mod circle;
mod clip;
mod color;
mod effect_layer;
mod fill;
mod framing;
mod geometry;
mod image;
mod opacity;
mod opacity_layer;
mod path;
mod private_text;
mod shader_fill;
mod shadow;
mod silhouette;
mod stream_image;
mod stroke;
mod text;
mod traced_outlines;

use crate::decoded_images::{DecodedImages, ImageDecodeError};
use crate::effect_registry::{DrawTarget, LeafEffects};
use crate::failure::{DrawFailure, Failures};
use crate::paint::{MissingStreamFrame, StreamFrames};
use crate::plan::LeafRecorder;
use crate::shader_fills::ShaderFills;
use crate::source_filters::SourceFilters;
use crate::text::{DestinationOpacity, ScopeTarget, TextPainting, failure_of as text_failure};
pub(crate) use blend::blend_mode;
pub(crate) use color::working_color;
pub(crate) use geometry::{
    TransformMapping, clip_rect, elliptical_rect_contour, pixel_rect, polygon_contour,
    rounded_rect, rounded_rect_contour, transform, transform_mapping,
};
use lavashell_core::prelude::{DrawCommand, NumberError, ShaderFillId, SourceFilterId};
use lavashell_core::shape::Shape;
use lavashell_core::surface::SurfaceId;
use lavashell_draw::{DrawError, LeafDraft, PathData, PositiveScalar, UnionField};
use lavashell_draw_text::TextError;
use lavashell_effect_quality::{EffectId, VariantId};
pub(crate) use opacity::record as record_opacity;
use std::cell::Cell;
use std::slice::Iter;
use std::sync::Arc;
use traced_outlines::TracedOutlines;

#[derive(Debug, thiserror::Error)]
pub(crate) enum BridgeError {
    #[error("a value of the command lies outside what the drawing library accepts")]
    Value(#[from] DrawError),
    #[error("the corner radii of a rounded rectangle are no numbers")]
    CornerRadii(#[source] NumberError),
    #[error("a gradient has no color stops")]
    GradientWithoutStops,
    #[error("the effect {effect:?} does not offer the variant {variant:?} for the draw")]
    UnofferedVariant {
        effect: EffectId,
        variant: VariantId,
    },
    #[error("no program is registered for the source filter {0:?}")]
    UnregisteredSourceFilter(SourceFilterId),
    #[error("no program is registered for the shader fill {0:?}")]
    UnregisteredShaderFill(ShaderFillId),
    #[error("the glyphs of a text cannot be placed")]
    Text(#[from] TextError),
    #[error("an image cannot be decoded for drawing")]
    Image(#[from] ImageDecodeError),
    #[error("a stream image has no frame to show")]
    StreamFrame(#[from] MissingStreamFrame),
}

impl BridgeError {
    pub(crate) fn failure(&self) -> DrawFailure {
        match self {
            Self::Value(error) => DrawFailure::of(error),
            Self::CornerRadii(error) => (*error).into(),
            Self::GradientWithoutStops => DrawFailure::GradientWithoutStops,
            Self::UnregisteredSourceFilter(_) => DrawFailure::UnregisteredSourceFilter,
            Self::UnregisteredShaderFill(_) => DrawFailure::UnregisteredShaderFill,
            Self::UnofferedVariant { .. } => DrawFailure::UnofferedEffectVariant,
            Self::Text(error) => text_failure(error),
            Self::Image(error) => error.failure(),
            Self::StreamFrame(MissingStreamFrame::Unbound) => DrawFailure::StreamUnbound,
            Self::StreamFrame(MissingStreamFrame::Stale) => DrawFailure::StreamStale,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LeafPlacement {
    pub pixels_per_dp: f64,
    pub below: DestinationOpacity,
}

pub(crate) struct Recording<'r> {
    surface: SurfaceId,
    failures: &'r Failures,
    streams: &'r StreamFrames,
    effects: LeafEffects<'r>,
    source_filters: &'r SourceFilters,
    shader_fills: &'r ShaderFills,
    text: &'r TextPainting,
    images: &'r DecodedImages,
    pixels_per_dp: f64,
    stretch_inside: Cell<f64>,
    below: Cell<DestinationOpacity>,
    depends_on_scale: Cell<bool>,
    traced_outlines: TracedOutlines,
}

impl<'r> Recording<'r> {
    pub fn new(
        recorder: LeafRecorder<'r>,
        effects: LeafEffects<'r>,
        placement: LeafPlacement,
    ) -> Self {
        Self {
            surface: recorder.surface,
            failures: recorder.failures,
            streams: recorder.streams,
            effects,
            source_filters: recorder.source_filters,
            shader_fills: recorder.shader_fills,
            text: recorder.text,
            images: recorder.images,
            pixels_per_dp: placement.pixels_per_dp,
            stretch_inside: Cell::new(1.0),
            below: Cell::new(placement.below),
            depends_on_scale: Cell::new(false),
            traced_outlines: TracedOutlines::default(),
        }
    }

    pub fn depends_on_scale(&self) -> bool {
        self.depends_on_scale.get()
    }

    pub fn device_pixels(&self, dp: f64) -> f64 {
        dp * self.target().pixels_per_dp * self.stretch_inside.get()
    }

    pub fn local_pixel_size(&self) -> f64 {
        self.device_pixels(1.0).recip()
    }

    pub const fn source_filters(&self) -> &'r SourceFilters {
        self.source_filters
    }

    pub const fn shader_fills(&self) -> &'r ShaderFills {
        self.shader_fills
    }

    pub const fn surface(&self) -> SurfaceId {
        self.surface
    }

    pub const fn text(&self) -> &'r TextPainting {
        self.text
    }

    pub const fn images(&self) -> &'r DecodedImages {
        self.images
    }

    fn traced_outline(
        &self,
        shape: &Shape,
        field: impl FnOnce() -> Result<Option<UnionField>, BridgeError>,
    ) -> Result<Arc<PathData>, BridgeError> {
        let pixel = PositiveScalar::new(self.local_pixel_size())?;
        self.traced_outlines.outline_of(shape, pixel, field)
    }

    pub fn below(&self) -> DestinationOpacity {
        self.below.get()
    }

    pub fn target(&self) -> DrawTarget {
        self.depends_on_scale.set(true);
        DrawTarget {
            pixels_per_dp: self.pixels_per_dp,
        }
    }

    pub fn record(&self, commands: &[DrawCommand], leaf: &mut LeafDraft) {
        self.record_scope(&mut commands.iter(), leaf);
    }

    fn record_scope(&self, commands: &mut Iter<'_, DrawCommand>, leaf: &mut LeafDraft) {
        while let Some(command) = commands.next() {
            if matches!(command, DrawCommand::Restore) {
                return;
            }
            if !command.is_structural() {
                self.record_drawn(command, leaf);
                continue;
            }
            if let Err(failure) = self.open_scope(command, commands, leaf) {
                self.leave_out(&failure);
                skip_scope(commands);
            }
            if ends_with_its_enclosing_scope(command) {
                return;
            }
        }
    }

    fn open_scope(
        &self,
        command: &DrawCommand,
        commands: &mut Iter<'_, DrawCommand>,
        leaf: &mut LeafDraft,
    ) -> Result<(), BridgeError> {
        let outside = self.below.get();
        self.below.set(outside.inside_scope(scope_target(command)));
        let opened = self.record_opened(command, commands, leaf);
        self.below.set(outside);
        opened
    }

    fn record_opened(
        &self,
        command: &DrawCommand,
        commands: &mut Iter<'_, DrawCommand>,
        leaf: &mut LeafDraft,
    ) -> Result<(), BridgeError> {
        let mut inside = |inner: &mut LeafDraft| self.record_scope(commands, inner);
        match command {
            DrawCommand::Clip { rect, corners } => clip::record(*rect, *corners, leaf, inside),
            DrawCommand::Transform(affine) => match transform_mapping(*affine)? {
                TransformMapping::Shown(moved) => {
                    self.stretched_by(affine.stretch(), || leaf.transformed(moved, inside));
                    Ok(())
                }
                TransformMapping::Collapsed => {
                    skip_scope(commands);
                    Ok(())
                }
            },
            DrawCommand::Opacity(alpha) => opacity::record(*alpha, leaf, inside),
            DrawCommand::OpacityLayer { alpha, bounds } => {
                opacity_layer::record(*alpha, *bounds, leaf, inside)
            }
            DrawCommand::EffectLayer {
                bounds,
                blend,
                blur,
                filter,
            } => effect_layer::record(self, *bounds, *blend, *blur, filter.as_ref(), leaf, inside),
            DrawCommand::Save => {
                inside(leaf);
                Ok(())
            }
            DrawCommand::Restore
            | DrawCommand::Backdrop { .. }
            | DrawCommand::Shadow { .. }
            | DrawCommand::Stroke { .. }
            | DrawCommand::Fill { .. }
            | DrawCommand::ShaderFill { .. }
            | DrawCommand::Image { .. }
            | DrawCommand::StreamImage { .. }
            | DrawCommand::Circle { .. }
            | DrawCommand::Path { .. }
            | DrawCommand::Text { .. }
            | DrawCommand::PrivateText { .. } => Ok(()),
        }
    }

    fn stretched_by<T>(&self, stretch: f64, record: impl FnOnce() -> T) -> T {
        let outside = self.stretch_inside.get();
        self.stretch_inside.set(outside * stretch);
        let recorded = record();
        self.stretch_inside.set(outside);
        recorded
    }

    fn record_drawn(&self, command: &DrawCommand, leaf: &mut LeafDraft) {
        let recorded = (self.effects.record(command, self, leaf))
            .unwrap_or_else(|| self.record_command(command, leaf));
        if let Err(failure) = recorded {
            self.leave_out(&failure);
        }
    }

    fn record_command(
        &self,
        command: &DrawCommand,
        leaf: &mut LeafDraft,
    ) -> Result<(), BridgeError> {
        match command {
            DrawCommand::Fill { shape, brush } => fill::record(self, shape, brush, leaf),
            DrawCommand::ShaderFill { shape, fill } => {
                shader_fill::record(self, *shape, fill, leaf)
            }
            DrawCommand::Stroke { shape, stroke } => stroke::record(self, shape, *stroke, leaf),
            DrawCommand::Shadow { shape, shadow } => shadow::record(self, shape, *shadow, leaf),
            DrawCommand::Circle {
                center,
                radius,
                brush,
            } => circle::record(*center, *radius, brush, leaf),
            DrawCommand::Path {
                start,
                segments,
                closed,
                brush,
                stroke,
            } => path::record(*start, segments, *closed, brush, *stroke, leaf),
            DrawCommand::Image {
                image,
                destination,
                frame,
            } => image::record(self, image, *destination, *frame, leaf),
            DrawCommand::StreamImage {
                image,
                destination,
                frame,
            } => stream_image::record(self.streams, image, *destination, *frame, leaf),
            DrawCommand::Text { text, rect, style } => text::record(self, text, *rect, style, leaf),
            DrawCommand::PrivateText { text, rect, style } => {
                private_text::record(self, text, *rect, style, leaf)
            }
            DrawCommand::Backdrop { .. }
            | DrawCommand::Save
            | DrawCommand::Restore
            | DrawCommand::Clip { .. }
            | DrawCommand::Opacity(_)
            | DrawCommand::OpacityLayer { .. }
            | DrawCommand::Transform(_)
            | DrawCommand::EffectLayer { .. } => Ok(()),
        }
    }

    fn leave_out(&self, failure: &BridgeError) {
        self.failures.record_caused(failure.failure(), failure);
    }
}

fn skip_scope(commands: &mut Iter<'_, DrawCommand>) {
    while let Some(command) = commands.next() {
        if matches!(command, DrawCommand::Restore) {
            return;
        }
        if command.is_structural() {
            skip_scope(commands);
            if ends_with_its_enclosing_scope(command) {
                return;
            }
        }
    }
}

const fn ends_with_its_enclosing_scope(command: &DrawCommand) -> bool {
    matches!(
        command,
        DrawCommand::Clip { .. } | DrawCommand::Transform(_)
    )
}

fn scope_target(command: &DrawCommand) -> ScopeTarget {
    match command {
        DrawCommand::Opacity(alpha) => opacity::scope_target(*alpha),
        DrawCommand::OpacityLayer { .. } | DrawCommand::EffectLayer { .. } => ScopeTarget::OwnLayer,
        DrawCommand::Save
        | DrawCommand::Restore
        | DrawCommand::Clip { .. }
        | DrawCommand::Transform(_)
        | DrawCommand::Backdrop { .. }
        | DrawCommand::Shadow { .. }
        | DrawCommand::Stroke { .. }
        | DrawCommand::Fill { .. }
        | DrawCommand::ShaderFill { .. }
        | DrawCommand::Image { .. }
        | DrawCommand::StreamImage { .. }
        | DrawCommand::Circle { .. }
        | DrawCommand::Path { .. }
        | DrawCommand::Text { .. }
        | DrawCommand::PrivateText { .. } => ScopeTarget::Destination,
    }
}
