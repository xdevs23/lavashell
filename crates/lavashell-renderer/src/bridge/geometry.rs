// SPDX-License-Identifier: GPL-3.0-only
use super::BridgeError;
use lavashell_core::prelude::{Dp, Point, Rect};
use lavashell_core::scene::Affine;
use lavashell_core::shape::{Corners, Radius};
use lavashell_draw::{
    AffineTransform, CornerRadii, CornerRadius, DrawError, PathCommand, PathContour, PixelRect,
    RoundedBox, RoundedRect, VectorPoint,
};

pub(crate) fn pixel_rect(rect: Rect) -> Result<PixelRect, DrawError> {
    PixelRect::from_origin_size(
        rect.x.get(),
        rect.y.get(),
        rect.width.get(),
        rect.height.get(),
    )
}

pub(crate) fn rounded_rect(
    shape: lavashell_core::shape::RoundedRect,
) -> Result<RoundedRect, BridgeError> {
    clip_rect(shape.rect, shape.corners.into())
}

pub(crate) fn field_box(
    shape: lavashell_core::shape::RoundedRect,
) -> Result<RoundedBox, BridgeError> {
    Ok(RoundedBox::of(&rounded_rect(shape)?)?)
}

pub(crate) fn clip_rect(rect: Rect, corners: Corners<Radius>) -> Result<RoundedRect, BridgeError> {
    let radius = |radius: Radius| CornerRadius::elliptical(radius.x.get(), radius.y.get());
    let corners = (corners.drawn_in(rect)).map_err(BridgeError::CornerRadii)?;
    Ok(RoundedRect::new(
        pixel_rect(rect)?,
        CornerRadii::new(
            radius(corners.top_left)?,
            radius(corners.top_right)?,
            radius(corners.bottom_right)?,
            radius(corners.bottom_left)?,
        ),
    ))
}

pub(crate) fn point(point: Point) -> Result<VectorPoint, DrawError> {
    VectorPoint::new(point.x.get(), point.y.get())
}

pub(crate) fn transform(affine: Affine) -> Result<AffineTransform, DrawError> {
    let Affine {
        xx,
        xy,
        yx,
        yy,
        translation,
    } = affine;
    AffineTransform::new([xx, yx, xy, yy, translation.x.get(), translation.y.get()])
}

pub(crate) enum TransformMapping {
    Shown(AffineTransform),
    Collapsed,
}

pub(crate) fn transform_mapping(affine: Affine) -> Result<TransformMapping, DrawError> {
    match transform(affine) {
        Ok(shown) => Ok(TransformMapping::Shown(shown)),
        Err(DrawError::SingularTransform(_)) => Ok(TransformMapping::Collapsed),
        Err(failure) => Err(failure),
    }
}

pub(crate) fn polygon_contour(points: &[Point]) -> Result<PathContour, DrawError> {
    let mut commands = points
        .iter()
        .enumerate()
        .map(|(index, &corner)| {
            let corner = point(corner)?;
            Ok(if index == 0 {
                PathCommand::MoveTo(corner)
            } else {
                PathCommand::LineTo(corner)
            })
        })
        .collect::<Result<Vec<_>, DrawError>>()?;
    commands.push(PathCommand::Close);
    Ok(PathContour::new(commands))
}

const QUARTER_CIRCLE_CUBIC_HANDLE: f64 = 0.552_284_749_830_793_4;

pub(crate) fn rounded_rect_contour(rect: Rect, corners: Corners) -> Result<PathContour, DrawError> {
    let Rect {
        x,
        y,
        width,
        height,
    } = rect;
    let (left, top, right, bottom) = (x.get(), y.get(), (x + width).get(), (y + height).get());
    let corner = |radius: Dp, (cx, cy): (f64, f64), from: (f64, f64), to: (f64, f64)| {
        let r = radius.get();
        let handle = r * QUARTER_CIRCLE_CUBIC_HANDLE;
        let start = (cx + from.0 * r, cy + from.1 * r);
        let end = (cx + to.0 * r, cy + to.1 * r);
        Ok::<_, DrawError>([
            PathCommand::LineTo(VectorPoint::new(start.0, start.1)?),
            PathCommand::CubicTo(
                VectorPoint::new(start.0 + to.0 * handle, start.1 + to.1 * handle)?,
                VectorPoint::new(end.0 + from.0 * handle, end.1 + from.1 * handle)?,
                VectorPoint::new(end.0, end.1)?,
            ),
        ])
    };
    let (tl, tr, br, bl) = (
        corners.top_left,
        corners.top_right,
        corners.bottom_right,
        corners.bottom_left,
    );
    let mut commands = vec![PathCommand::MoveTo(VectorPoint::new(left + tl.get(), top)?)];
    for arc in [
        corner(
            tr,
            (right - tr.get(), top + tr.get()),
            (0.0, -1.0),
            (1.0, 0.0),
        )?,
        corner(
            br,
            (right - br.get(), bottom - br.get()),
            (1.0, 0.0),
            (0.0, 1.0),
        )?,
        corner(
            bl,
            (left + bl.get(), bottom - bl.get()),
            (0.0, 1.0),
            (-1.0, 0.0),
        )?,
        corner(
            tl,
            (left + tl.get(), top + tl.get()),
            (-1.0, 0.0),
            (0.0, -1.0),
        )?,
    ] {
        commands.extend(arc);
    }
    commands.push(PathCommand::Close);
    Ok(PathContour::new(commands))
}
