// SPDX-License-Identifier: GPL-3.0-only
use super::{GroupId, Painted, PaintedLeaf};
use crate::effects::SourceFilter;
use crate::geometry::Rect;
use crate::scene::tree::{Group, GroupScope, GroupValues};
use crate::scene::{Affine, DrawCommand};
use crate::shape::{Corners, Radius, RoundedRect};
use crate::units::NonNegativeDp;

#[derive(Default)]
pub(in crate::view) struct Canvas {
    top: Level,
    open: Vec<OpenLevel>,
}

#[derive(Default)]
struct Level {
    items: Vec<Painted>,
    leaf: Vec<DrawCommand>,
}

struct OpenLevel {
    kind: LevelKind,
    level: Level,
}

enum LevelKind {
    Scope(Scope),
    Group { id: GroupId, group: Group },
}

pub(in crate::view) struct Scope(GroupValues);

impl Scope {
    pub fn transform(transform: Affine) -> Self {
        Self(GroupValues {
            transform,
            ..GroupValues::default()
        })
    }

    pub fn opacity(opacity: f64) -> Self {
        Self(GroupValues {
            opacity,
            ..GroupValues::default()
        })
    }

    pub fn clip(rect: Rect, corners: Corners<Radius>) -> Self {
        Self(match corners.circular() {
            Some(corners) => GroupValues {
                clip: Some(RoundedRect::new(rect, corners)),
                ..GroupValues::default()
            },
            None => GroupValues {
                scope: Some(GroupScope::Clip { rect, corners }.into()),
                ..GroupValues::default()
            },
        })
    }

    pub fn effect(bounds: Rect, blur: NonNegativeDp, filter: Option<SourceFilter>) -> Self {
        Self(GroupValues {
            scope: Some(
                GroupScope::Effect {
                    bounds,
                    blur,
                    filter,
                }
                .into(),
            ),
            ..GroupValues::default()
        })
    }
}

impl Level {
    fn nest(&mut self, item: Painted) {
        self.flush();
        self.items.push(item);
    }

    fn flush(&mut self) {
        if !self.leaf.is_empty() {
            let commands = std::mem::take(&mut self.leaf).into();
            self.items
                .push(Painted::Leaf(PaintedLeaf::Commands(commands)));
        }
    }

    fn finish(mut self) -> Vec<Painted> {
        self.flush();
        self.items
    }

    fn close(&mut self, kind: LevelKind, inner: Self) {
        match kind {
            LevelKind::Scope(Scope(values)) if inner.items.is_empty() => {
                let restores = values.open(&mut self.leaf);
                self.leaf.extend(inner.leaf);
                restores.close(&mut self.leaf);
            }
            LevelKind::Scope(Scope(values)) => {
                self.nest(Painted::Scope {
                    values,
                    items: inner.finish(),
                });
            }
            LevelKind::Group { id, group } => {
                let items = inner.finish().into();
                self.nest(Painted::Group { id, group, items });
            }
        }
    }
}

impl Canvas {
    fn current(&mut self) -> &mut Level {
        match self.open.last_mut() {
            Some(open) => &mut open.level,
            None => &mut self.top,
        }
    }

    pub fn commands(&mut self) -> &mut Vec<DrawCommand> {
        &mut self.current().leaf
    }

    pub fn push(&mut self, command: DrawCommand) {
        self.commands().push(command);
    }

    pub fn nest(&mut self, item: Painted) {
        self.current().nest(item);
    }

    pub fn append(&mut self, items: Vec<Painted>) {
        for item in items {
            match item {
                Painted::Leaf(PaintedLeaf::Commands(commands))
                    if self.current().leaf.is_empty() =>
                {
                    self.nest(Painted::Leaf(PaintedLeaf::Commands(commands)));
                }
                Painted::Leaf(PaintedLeaf::Commands(commands)) => {
                    self.commands().extend(commands.iter().cloned());
                }
                item => self.nest(item),
            }
        }
    }

    pub fn open_scope(&mut self, scope: Scope) {
        self.open(LevelKind::Scope(scope));
    }

    pub fn open_group(&mut self, id: GroupId, group: Group) {
        self.open(LevelKind::Group { id, group });
    }

    fn open(&mut self, kind: LevelKind) {
        let level = Level::default();
        self.open.push(OpenLevel { kind, level });
    }

    pub fn close(&mut self) {
        if let Some(OpenLevel { kind, level }) = self.open.pop() {
            self.current().close(kind, level);
        }
    }

    pub fn finish(mut self) -> Vec<Painted> {
        while !self.open.is_empty() {
            self.close();
        }
        self.top.finish()
    }
}
