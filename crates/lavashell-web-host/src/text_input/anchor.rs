// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::geometry::Rect;
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CssPoint {
    x: f64,
    y: f64,
}

impl CssPoint {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    #[must_use]
    pub fn new(x: f64, y: f64) -> Option<Self> {
        (x.is_finite() && y.is_finite()).then_some(Self { x, y })
    }

    #[must_use]
    pub const fn x(self) -> f64 {
        self.x
    }

    #[must_use]
    pub const fn y(self) -> f64 {
        self.y
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CssSize {
    width: f64,
    height: f64,
}

impl CssSize {
    #[must_use]
    pub fn new(width: f64, height: f64) -> Option<Self> {
        (width.is_finite() && height.is_finite() && width >= 0.0 && height >= 0.0)
            .then_some(Self { width, height })
    }

    #[must_use]
    pub const fn width(self) -> f64 {
        self.width
    }

    #[must_use]
    pub const fn height(self) -> f64 {
        self.height
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CssRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl CssRect {
    #[must_use]
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Option<Self> {
        let valid = x.is_finite()
            && y.is_finite()
            && width.is_finite()
            && height.is_finite()
            && width >= 0.0
            && height >= 0.0;
        valid.then_some(Self {
            x,
            y,
            width,
            height,
        })
    }

    #[must_use]
    pub const fn x(self) -> f64 {
        self.x
    }

    #[must_use]
    pub const fn y(self) -> f64 {
        self.y
    }

    #[must_use]
    pub const fn width(self) -> f64 {
        self.width
    }

    #[must_use]
    pub const fn height(self) -> f64 {
        self.height
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CssEdges {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

impl CssEdges {
    pub const ZERO: Self = Self {
        left: 0.0,
        right: 0.0,
        top: 0.0,
        bottom: 0.0,
    };

    #[must_use]
    pub fn new(left: f64, right: f64, top: f64, bottom: f64) -> Option<Self> {
        let edges = [left, right, top, bottom];
        let valid = edges
            .into_iter()
            .all(|edge| edge.is_finite() && edge >= 0.0);
        valid.then_some(Self {
            left,
            right,
            top,
            bottom,
        })
    }

    #[must_use]
    pub const fn left(self) -> f64 {
        self.left
    }

    #[must_use]
    pub const fn right(self) -> f64 {
        self.right
    }

    #[must_use]
    pub const fn top(self) -> f64 {
        self.top
    }

    #[must_use]
    pub const fn bottom(self) -> f64 {
        self.bottom
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinearTransform2d {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
}

impl LinearTransform2d {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
    };

    #[must_use]
    pub fn new(a: f64, b: f64, c: f64, d: f64) -> Option<Self> {
        [a, b, c, d]
            .into_iter()
            .all(f64::is_finite)
            .then_some(Self { a, b, c, d })
    }

    #[must_use]
    pub fn scale(scale_x: f64, scale_y: f64) -> Option<Self> {
        Self::new(scale_x, 0.0, 0.0, scale_y)
    }

    #[must_use]
    pub fn rotate(radians: f64) -> Option<Self> {
        if !radians.is_finite() {
            return None;
        }
        let (sin, cos) = radians.sin_cos();
        Self::new(cos, sin, -sin, cos)
    }

    #[must_use]
    pub fn compose(self, inner: Self) -> Option<Self> {
        Self::new(
            self.a * inner.a + self.c * inner.b,
            self.b * inner.a + self.d * inner.b,
            self.a * inner.c + self.c * inner.d,
            self.b * inner.c + self.d * inner.d,
        )
    }

    #[must_use]
    pub fn inverse(self) -> Option<Self> {
        let determinant = self.a * self.d - self.b * self.c;
        if !determinant.is_finite() || determinant == 0.0 {
            return None;
        }
        Self::new(
            self.d / determinant,
            -self.b / determinant,
            -self.c / determinant,
            self.a / determinant,
        )
    }

    #[must_use]
    pub fn parse_css_transform(value: &str) -> Option<Self> {
        let trimmed = value.trim();
        if trimmed.is_empty() || trimmed == "none" {
            return Some(Self::IDENTITY);
        }
        if let Some(inner) = trimmed
            .strip_prefix("matrix(")
            .and_then(|rest| rest.strip_suffix(')'))
        {
            let parts = parse_comma_numbers::<6>(inner)?;
            return Self::new(parts[0], parts[1], parts[2], parts[3]);
        }
        if let Some(inner) = trimmed
            .strip_prefix("matrix3d(")
            .and_then(|rest| rest.strip_suffix(')'))
        {
            let parts = parse_comma_numbers::<16>(inner)?;
            if parts[3] != 0.0 || parts[7] != 0.0 || parts[15] == 0.0 {
                return None;
            }
            let w = parts[15];
            return Self::new(parts[0] / w, parts[1] / w, parts[4] / w, parts[5] / w);
        }
        None
    }

    #[must_use]
    pub fn parse_css_scale(value: &str) -> Option<Self> {
        let trimmed = value.trim();
        if trimmed.is_empty() || trimmed == "none" {
            return Some(Self::IDENTITY);
        }
        let mut parts = trimmed.split_whitespace();
        let scale_x = parse_scale_factor(parts.next()?)?;
        let Some(second) = parts.next() else {
            return Self::scale(scale_x, scale_x);
        };
        let scale_y = parse_scale_factor(second)?;
        if let Some(third) = parts.next()
            && parse_scale_factor(third).is_none()
        {
            return None;
        }
        if parts.next().is_some() {
            return None;
        }
        Self::scale(scale_x, scale_y)
    }

    #[must_use]
    pub fn parse_css_rotate(value: &str) -> Option<Self> {
        let trimmed = value.trim();
        if trimmed.is_empty() || trimmed == "none" {
            return Some(Self::IDENTITY);
        }
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        match tokens.as_slice() {
            [angle] => Self::rotate(parse_css_angle(angle)?),
            [axis_x, axis_y, axis_z, angle] => {
                let x = parse_finite_number(axis_x)?;
                let y = parse_finite_number(axis_y)?;
                let z = parse_finite_number(axis_z)?;
                if x != 0.0 || y != 0.0 || z == 0.0 {
                    return None;
                }
                Self::rotate(parse_css_angle(angle)? * z.signum())
            }
            _ => None,
        }
    }

    fn map_rect(
        self,
        origin: CssPoint,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    ) -> Option<CssRect> {
        let min_x = origin.x
            + self.a * x
            + self.c * y
            + (self.a * width).min(0.0)
            + (self.c * height).min(0.0);
        let min_y = origin.y
            + self.b * x
            + self.d * y
            + (self.b * width).min(0.0)
            + (self.d * height).min(0.0);
        let mapped_width = (self.a * width).abs() + (self.c * height).abs();
        let mapped_height = (self.b * width).abs() + (self.d * height).abs();
        CssRect::new(min_x, min_y, mapped_width, mapped_height)
    }
}

fn parse_finite_number(token: &str) -> Option<f64> {
    let parsed = token.trim().parse::<f64>().ok()?;
    parsed.is_finite().then_some(parsed)
}

fn parse_comma_numbers<const N: usize>(input: &str) -> Option<[f64; N]> {
    let mut values = [0.0; N];
    let mut parts = input.split(',');
    for slot in &mut values {
        *slot = parse_finite_number(parts.next()?)?;
    }
    parts.next().is_none().then_some(values)
}

fn parse_scale_factor(token: &str) -> Option<f64> {
    if let Some(percent) = token.strip_suffix('%') {
        return parse_finite_number(percent).map(|value| value / 100.0);
    }
    parse_finite_number(token)
}

fn parse_css_angle(token: &str) -> Option<f64> {
    if let Some(degrees) = token.strip_suffix("deg") {
        return parse_finite_number(degrees).map(f64::to_radians);
    }
    if let Some(gradians) = token.strip_suffix("grad") {
        return parse_finite_number(gradians).map(|value| value * (PI / 200.0));
    }
    if let Some(radians) = token.strip_suffix("rad") {
        return parse_finite_number(radians);
    }
    if let Some(turns) = token.strip_suffix("turn") {
        return parse_finite_number(turns).map(|value| value * TAU);
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnchorCanvas {
    border_origin: CssPoint,
    chrome: CssEdges,
    content_size: CssSize,
    content_bounds: CssRect,
    transform: LinearTransform2d,
}

impl AnchorCanvas {
    #[must_use]
    pub fn new(
        bounding_rect: CssRect,
        border_box: CssSize,
        chrome: CssEdges,
        transform: LinearTransform2d,
    ) -> Option<Self> {
        let min_x =
            (transform.a * border_box.width).min(0.0) + (transform.c * border_box.height).min(0.0);
        let min_y =
            (transform.b * border_box.width).min(0.0) + (transform.d * border_box.height).min(0.0);
        let border_origin = CssPoint::new(bounding_rect.x - min_x, bounding_rect.y - min_y)?;
        let content_size = CssSize::new(
            (border_box.width - chrome.left - chrome.right).max(0.0),
            (border_box.height - chrome.top - chrome.bottom).max(0.0),
        )?;
        let content_bounds = transform.map_rect(
            border_origin,
            chrome.left,
            chrome.top,
            content_size.width,
            content_size.height,
        )?;
        Some(Self {
            border_origin,
            chrome,
            content_size,
            content_bounds,
            transform,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedContainingBlock {
    origin: CssPoint,
    inverse: LinearTransform2d,
}

impl FixedContainingBlock {
    pub const VIEWPORT: Self = Self {
        origin: CssPoint::ZERO,
        inverse: LinearTransform2d::IDENTITY,
    };

    #[must_use]
    pub fn new(origin: CssPoint, transform: LinearTransform2d) -> Option<Self> {
        let inverse = transform.inverse()?;
        Some(Self { origin, inverse })
    }
}

#[must_use]
pub fn place_input_anchor(
    caret: Rect,
    canvas: AnchorCanvas,
    viewport: Option<CssSize>,
    container: FixedContainingBlock,
) -> Option<CssRect> {
    let caret_x = caret.x.get();
    let caret_y = caret.y.get();
    let caret_width = caret.width.get();
    let caret_height = caret.height.get();
    if ![caret_x, caret_y, caret_width, caret_height]
        .into_iter()
        .all(f64::is_finite)
    {
        return None;
    }
    let local_width = caret_width.clamp(0.0, canvas.content_size.width);
    let local_height = caret_height.clamp(0.0, canvas.content_size.height);
    let local_x = caret_x.clamp(0.0, (canvas.content_size.width - local_width).max(0.0));
    let local_y = caret_y.clamp(0.0, (canvas.content_size.height - local_height).max(0.0));
    let mapped = canvas.transform.map_rect(
        canvas.border_origin,
        canvas.chrome.left + local_x,
        canvas.chrome.top + local_y,
        local_width,
        local_height,
    )?;
    let (viewport_x, viewport_width) = clamp_viewport_axis(
        mapped.x,
        mapped.width,
        canvas.content_bounds.x,
        canvas.content_bounds.width,
        viewport.map(CssSize::width),
    );
    let (viewport_y, viewport_height) = clamp_viewport_axis(
        mapped.y,
        mapped.height,
        canvas.content_bounds.y,
        canvas.content_bounds.height,
        viewport.map(CssSize::height),
    );
    container.inverse.map_rect(
        CssPoint::ZERO,
        viewport_x - container.origin.x,
        viewport_y - container.origin.y,
        viewport_width,
        viewport_height,
    )
}

fn clamp_viewport_axis(
    position: f64,
    length: f64,
    canvas_start: f64,
    canvas_length: f64,
    viewport_length: Option<f64>,
) -> (f64, f64) {
    let valid_viewport = viewport_length.filter(|value| *value > 0.0);
    let max_in_canvas = canvas_length.max(1.0);
    let max_length = match valid_viewport {
        Some(viewport) => max_in_canvas.min(viewport),
        None => max_in_canvas,
    };
    let min_length = 1.0_f64.min(max_length);
    let clamped_length = length.max(min_length).min(max_length);
    let mut clamped_position = position.clamp(
        canvas_start,
        (canvas_start + canvas_length - clamped_length).max(canvas_start),
    );
    if let Some(viewport) = valid_viewport {
        clamped_position = clamped_position.clamp(0.0, (viewport - clamped_length).max(0.0));
    }
    (clamped_position, clamped_length)
}
