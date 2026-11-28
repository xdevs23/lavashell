// SPDX-License-Identifier: GPL-3.0-only
use crate::DrawError;
use crate::blend::BlendMode;
use crate::blur::{BlurEdgeMode, BlurPyramidPlan};
use crate::color::WorkingColor;
use crate::geometry::{AffineTransform, PixelExtent, PixelRect, RoundedRect, VectorPoint};
use crate::paint::Paint;
use crate::path::{FillRule, PathCommand, PathData};
use crate::scalar::{PositiveScalar, UnitInterval};
use crate::shadow::{RoundedShadow, SHADOW_REACH_SIGMAS};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandKind {
    FillRoundedRect,
    FillBand,
    FillPath,
    RoundedShadow,
    BackdropBlur,
    Clip,
    Transform,
    Group,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LeafId(u64);

#[derive(Clone, Debug, PartialEq)]
pub enum PrimitiveCommand {
    FillRoundedRect {
        shape: RoundedRect,
        paint: Paint,
    },
    FillBand {
        outer: RoundedRect,
        inner: RoundedRect,
        paint: Paint,
    },
    FillPath {
        path: Arc<PathData>,
        rule: FillRule,
        paint: Paint,
    },
    RoundedShadow(RoundedShadow),
}

impl PrimitiveCommand {
    #[must_use]
    pub const fn kind(&self) -> CommandKind {
        match self {
            Self::FillRoundedRect { .. } => CommandKind::FillRoundedRect,
            Self::FillBand { .. } => CommandKind::FillBand,
            Self::FillPath { .. } => CommandKind::FillPath,
            Self::RoundedShadow(_) => CommandKind::RoundedShadow,
        }
    }

    fn drawn_area(&self, transform: AffineTransform) -> Result<PixelRect, DrawError> {
        match self {
            Self::FillRoundedRect { shape, .. } => transform.transform_rect_bounds(shape.rect),
            Self::FillBand { outer, .. } => transform.transform_rect_bounds(outer.rect),
            Self::FillPath { path, .. } => PixelRect::bounding(
                (path.contours().iter())
                    .flat_map(|contour| contour.commands().iter().flat_map(command_points))
                    .map(|point| transform.apply(point.x(), point.y())),
            ),
            Self::RoundedShadow(shadow) => transform.transform_rect_bounds(
                shadow
                    .caster
                    .rect
                    .grown(shadow.sigma.get() * SHADOW_REACH_SIGMAS)?,
            ),
        }
    }
}

fn command_points(command: &PathCommand) -> impl Iterator<Item = VectorPoint> {
    let points = match *command {
        PathCommand::MoveTo(to) | PathCommand::LineTo(to) => [Some(to), None, None],
        PathCommand::QuadTo(control, to) => [Some(control), Some(to), None],
        PathCommand::CubicTo(first, second, to) => [Some(first), Some(second), Some(to)],
        PathCommand::Close => [None; 3],
    };
    points.into_iter().flatten()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Group {
    pub opacity: UnitInterval,
    pub blend: BlendMode,
    pub blur: Option<PositiveScalar>,
}

impl Group {
    #[must_use]
    pub const fn with_opacity(opacity: UnitInterval) -> Self {
        Self {
            opacity,
            blend: BlendMode::SrcOver,
            blur: None,
        }
    }

    pub(crate) fn drawn_area(
        self,
        children: SceneCommands<'_>,
        transform: AffineTransform,
    ) -> Result<DrawnArea, DrawError> {
        if self.blend.changes_destination_under_transparent_source() {
            return Ok(DrawnArea::Everywhere);
        }
        let children = children.drawn_area(transform)?;
        match self.blur {
            Some(sigma) => children.grown(
                BlurPyramidPlan::largest_reach(sigma)
                    .map_err(DrawError::lowering(CommandKind::Group))?,
            ),
            None => Ok(children),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropBlur {
    pub region: RoundedRect,
    pub sigma: PositiveScalar,
    pub edge_mode: BlurEdgeMode,
    pub tint: Option<WorkingColor>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SceneScope {
    Clip(RoundedRect),
    Transform(AffineTransform),
    Group(Group),
}

impl SceneScope {
    #[must_use]
    pub const fn kind(&self) -> CommandKind {
        match self {
            Self::Clip(_) => CommandKind::Clip,
            Self::Transform(_) => CommandKind::Transform,
            Self::Group(_) => CommandKind::Group,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum SceneEntry {
    Primitive(PrimitiveCommand),
    BackdropBlur(BackdropBlur),
    Scope { scope: SceneScope, entries: usize },
    Retained(RetainedLeaf),
}

#[derive(Clone, Copy, Debug)]
pub enum SceneItem<'scene> {
    Primitive(&'scene PrimitiveCommand),
    BackdropBlur(&'scene BackdropBlur),
    Scoped {
        scope: &'scene SceneScope,
        commands: SceneCommands<'scene>,
    },
    Retained(&'scene RetainedLeaf),
}

#[derive(Clone, Copy, Debug)]
pub struct SceneCommands<'scene> {
    entries: &'scene [SceneEntry],
}

impl<'scene> SceneCommands<'scene> {
    #[must_use]
    pub fn items(self) -> SceneItems<'scene> {
        SceneItems {
            remaining: self.entries,
        }
    }

    pub(crate) fn drawn_area(self, transform: AffineTransform) -> Result<DrawnArea, DrawError> {
        self.items().try_fold(DrawnArea::Nothing, |area, item| {
            Ok(area.union(item.drawn_area(transform)?))
        })
    }

    pub(crate) fn reach_of_backdrops_in_same_target(
        self,
        extent: PixelExtent,
    ) -> Result<f64, DrawError> {
        self.items().try_fold(0.0, |reach, item| {
            let added = match item {
                SceneItem::BackdropBlur(blur) => {
                    BlurPyramidPlan::plan(blur.sigma, blur.edge_mode, extent)
                        .map_err(DrawError::lowering(CommandKind::BackdropBlur))?
                        .reach()
                }
                SceneItem::Scoped {
                    scope: SceneScope::Clip(_) | SceneScope::Transform(_),
                    commands,
                } => commands.reach_of_backdrops_in_same_target(extent)?,
                SceneItem::Retained(leaf) => {
                    leaf.commands().reach_of_backdrops_in_same_target(extent)?
                }
                SceneItem::Primitive(_)
                | SceneItem::Scoped {
                    scope: SceneScope::Group(_),
                    ..
                } => 0.0,
            };
            Ok(reach + added)
        })
    }
}

pub struct SceneItems<'scene> {
    remaining: &'scene [SceneEntry],
}

impl<'scene> Iterator for SceneItems<'scene> {
    type Item = SceneItem<'scene>;

    fn next(&mut self) -> Option<SceneItem<'scene>> {
        let (first, rest) = self.remaining.split_first()?;
        self.remaining = rest;
        Some(match first {
            SceneEntry::Primitive(primitive) => SceneItem::Primitive(primitive),
            SceneEntry::BackdropBlur(blur) => SceneItem::BackdropBlur(blur),
            SceneEntry::Retained(leaf) => SceneItem::Retained(leaf),
            SceneEntry::Scope { scope, entries } => {
                let (inside, after) = rest.split_at(*entries);
                self.remaining = after;
                SceneItem::Scoped {
                    scope,
                    commands: SceneCommands { entries: inside },
                }
            }
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DrawnArea {
    Nothing,
    Within(PixelRect),
    Everywhere,
}

impl DrawnArea {
    fn union(self, other: Self) -> Self {
        match (self, other) {
            (Self::Everywhere, _) | (_, Self::Everywhere) => Self::Everywhere,
            (Self::Nothing, area) | (area, Self::Nothing) => area,
            (Self::Within(first), Self::Within(second)) => Self::Within(first.union(second)),
        }
    }

    fn within(self, clip: PixelRect) -> Self {
        match self {
            Self::Nothing => Self::Nothing,
            Self::Everywhere => Self::Within(clip),
            Self::Within(area) => area.intersect(clip).map_or(Self::Nothing, Self::Within),
        }
    }

    fn grown(self, margin: f64) -> Result<Self, DrawError> {
        Ok(match self {
            Self::Within(area) => Self::Within(area.grown(margin)?),
            Self::Nothing | Self::Everywhere => self,
        })
    }

    pub(crate) fn placed(self, transform: AffineTransform) -> Result<Self, DrawError> {
        Ok(match self {
            Self::Within(area) => Self::Within(transform.transform_rect_bounds(area)?),
            Self::Nothing | Self::Everywhere => self,
        })
    }

    #[must_use]
    pub fn meets(self, scissor: PixelRect) -> bool {
        match self {
            Self::Nothing => false,
            Self::Within(area) => area.overlaps(scissor),
            Self::Everywhere => true,
        }
    }
}

impl SceneItem<'_> {
    fn drawn_area(self, transform: AffineTransform) -> Result<DrawnArea, DrawError> {
        let area = match self {
            SceneItem::Primitive(primitive) => DrawnArea::Within(
                primitive
                    .drawn_area(transform)
                    .map_err(DrawError::lowering(primitive.kind()))?,
            ),
            SceneItem::BackdropBlur(blur) => DrawnArea::Within(
                transform
                    .transform_rect_bounds(blur.region.rect)
                    .map_err(DrawError::lowering(CommandKind::BackdropBlur))?,
            ),
            SceneItem::Retained(leaf) => leaf.commands().drawn_area(transform)?,
            SceneItem::Scoped { scope, commands } => match scope {
                SceneScope::Clip(clip) => commands.drawn_area(transform)?.within(
                    transform
                        .transform_rect_bounds(clip.rect)
                        .map_err(DrawError::lowering(CommandKind::Clip))?,
                ),
                SceneScope::Transform(inner) => commands.drawn_area(
                    transform
                        .concat(*inner)
                        .map_err(DrawError::lowering(CommandKind::Transform))?,
                )?,
                SceneScope::Group(group) => group.drawn_area(commands, transform)?,
            },
        };
        Ok(area)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RetainedLeaf {
    id: LeafId,
    drawn_area: DrawnArea,
    entries: Arc<[SceneEntry]>,
}

impl RetainedLeaf {
    #[must_use]
    pub const fn id(&self) -> LeafId {
        self.id
    }

    #[must_use]
    pub const fn drawn_area(&self) -> DrawnArea {
        self.drawn_area
    }

    #[must_use]
    pub fn commands(&self) -> SceneCommands<'_> {
        SceneCommands {
            entries: &self.entries,
        }
    }
}

#[derive(Debug, Default)]
pub struct LeafDraft {
    entries: Vec<SceneEntry>,
}

impl LeafDraft {
    pub fn fill_rounded_rect(&mut self, shape: RoundedRect, paint: Paint) {
        self.push_primitive(PrimitiveCommand::FillRoundedRect { shape, paint });
    }

    pub fn fill_band(&mut self, outer: RoundedRect, inner: RoundedRect, paint: Paint) {
        self.push_primitive(PrimitiveCommand::FillBand {
            outer,
            inner,
            paint,
        });
    }

    pub fn fill_path(&mut self, path: Arc<PathData>, rule: FillRule, paint: Paint) {
        self.push_primitive(PrimitiveCommand::FillPath { path, rule, paint });
    }

    pub fn rounded_shadow(&mut self, shadow: RoundedShadow) {
        self.push_primitive(PrimitiveCommand::RoundedShadow(shadow));
    }

    pub fn backdrop_blur(&mut self, blur: BackdropBlur) {
        self.entries.push(SceneEntry::BackdropBlur(blur));
    }

    pub fn clipped(&mut self, clip: RoundedRect, build: impl FnOnce(&mut Self)) {
        self.push_scope(SceneScope::Clip(clip), build);
    }

    pub fn transformed(&mut self, transform: AffineTransform, build: impl FnOnce(&mut Self)) {
        self.push_scope(SceneScope::Transform(transform), build);
    }

    pub fn grouped(&mut self, group: Group, build: impl FnOnce(&mut Self)) {
        self.push_scope(SceneScope::Group(group), build);
    }

    pub fn place_retained(&mut self, leaf: &RetainedLeaf) {
        self.entries.push(SceneEntry::Retained(leaf.clone()));
    }

    fn push_primitive(&mut self, primitive: PrimitiveCommand) {
        self.entries.push(SceneEntry::Primitive(primitive));
    }

    fn push_scope(&mut self, scope: SceneScope, build: impl FnOnce(&mut Self)) {
        let start = self.entries.len();
        self.entries.push(SceneEntry::Scope { scope, entries: 0 });
        build(self);
        let inside = self.entries.len() - start - 1;
        if inside == 0 {
            self.entries.truncate(start);
        } else if let Some(SceneEntry::Scope { entries, .. }) = self.entries.get_mut(start) {
            *entries = inside;
        }
    }
}

#[derive(Debug, Default)]
pub struct FrameSession {
    entries: Vec<SceneEntry>,
    next_leaf: u64,
}

impl FrameSession {
    pub fn begin(&mut self, extent: PixelExtent) -> FrameDraft<'_> {
        self.entries.clear();
        FrameDraft {
            extent,
            clear_color: WorkingColor::TRANSPARENT,
            damage: None,
            entries: &mut self.entries,
        }
    }

    pub fn record_retained(
        &mut self,
        build: impl FnOnce(&mut LeafDraft),
    ) -> Result<RetainedLeaf, DrawError> {
        let mut draft = LeafDraft::default();
        build(&mut draft);
        let commands = SceneCommands {
            entries: &draft.entries,
        };
        let drawn_area = commands.drawn_area(AffineTransform::IDENTITY)?;
        self.next_leaf += 1;
        Ok(RetainedLeaf {
            id: LeafId(self.next_leaf),
            drawn_area,
            entries: draft.entries.into(),
        })
    }
}

#[derive(Debug)]
pub struct FrameDraft<'session> {
    extent: PixelExtent,
    clear_color: WorkingColor,
    damage: Option<PixelRect>,
    entries: &'session mut Vec<SceneEntry>,
}

impl<'session> FrameDraft<'session> {
    pub fn clear(&mut self, color: WorkingColor) {
        self.clear_color = color;
    }

    pub fn set_damage(&mut self, rect: PixelRect) {
        self.damage = Some(rect);
    }

    pub fn draw(&mut self, build: impl FnOnce(&mut LeafDraft)) {
        let mut leaf = LeafDraft {
            entries: std::mem::take(self.entries),
        };
        build(&mut leaf);
        *self.entries = leaf.entries;
    }

    pub fn place_retained(&mut self, leaf: &RetainedLeaf) {
        self.draw(|draft| draft.place_retained(leaf));
    }

    #[must_use]
    pub fn finish_borrowed(self) -> FrameSceneRef<'session> {
        FrameSceneRef {
            extent: self.extent,
            clear_color: self.clear_color,
            damage: self.damage,
            commands: SceneCommands {
                entries: self.entries,
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FrameSceneRef<'session> {
    extent: PixelExtent,
    clear_color: WorkingColor,
    damage: Option<PixelRect>,
    commands: SceneCommands<'session>,
}

impl<'session> FrameSceneRef<'session> {
    #[must_use]
    pub const fn extent(&self) -> PixelExtent {
        self.extent
    }

    #[must_use]
    pub const fn clear_color(&self) -> WorkingColor {
        self.clear_color
    }

    #[must_use]
    pub fn scissor(&self) -> Option<PixelRect> {
        let full = PixelRect::from_extent(self.extent);
        match self.damage {
            None => Some(full),
            Some(damage) => damage.intersect(full).map(PixelRect::covered_pixels),
        }
    }

    #[must_use]
    pub const fn commands(&self) -> SceneCommands<'session> {
        self.commands
    }
}
