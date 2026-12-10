// SPDX-License-Identifier: GPL-3.0-only
use super::{
    ContentGeneration, GroupScope, GroupValues, LeafContent, NamespaceId, Namespaces, NodeKey,
    PaintVisitor, PlacedLeaf, Presented, Rect,
};
use crate::geometry::Viewport;
use crate::retained::Extent;
use crate::scene::Affine;
use crate::units::Dp;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

#[derive(Default)]
pub struct DamageTracker {
    viewport: Option<Viewport>,
    records: HashMap<NodeKey, Record>,
    presentation: u64,
}

struct Record {
    placed: Option<u64>,
    painted: PaintedNode,
    presentation: u64,
}

#[derive(PartialEq)]
enum PaintedNode {
    Group {
        values: GroupValues,
        output: Option<Rect>,
    },
    Graft(NamespaceId),
    Leaf {
        generation: ContentGeneration,
        output: Option<Rect>,
    },
}

#[derive(Clone, Copy)]
struct Enclosing {
    changed: bool,
    contributing: Option<Rect>,
    visible: Option<Rect>,
    reach: Dp,
}

struct Pass<'a> {
    scene: &'a Namespaces,
    records: &'a mut HashMap<NodeKey, Record>,
    presentation: u64,
    pixel: Dp,
    scope: Enclosing,
    damage: Option<Rect>,
}

impl DamageTracker {
    pub fn invalidate(&mut self) {
        self.viewport = None;
        self.records.clear();
        self.presentation = 0;
    }

    pub fn damage(&mut self, scene: Presented<'_>, viewport: Viewport) -> Option<Rect> {
        self.presentation += 1;
        let presentation = self.presentation;
        let area = Rect::from_size(viewport.size);
        let mut pass = Pass {
            scene: scene.namespaces,
            records: &mut self.records,
            presentation,
            pixel: viewport.pixel(),
            scope: Enclosing {
                changed: false,
                contributing: Some(area),
                visible: Some(area),
                reach: Dp::ZERO,
            },
            damage: (self.viewport != Some(viewport)).then_some(area),
        };
        scene.paint_order().walk(&mut pass);
        let Pass { mut damage, .. } = pass;
        self.records.retain(|_, record| {
            if record.presentation != presentation {
                record
                    .output()
                    .into_iter()
                    .for_each(|gone| add(&mut damage, gone));
            }
            record.presentation == presentation
        });
        self.viewport = Some(viewport);
        damage.and_then(|r| whole(r, area))
    }
}

impl Pass<'_> {
    fn filtered_output(
        &self,
        clipped: Enclosing,
        scope: &GroupScope,
        world: Affine,
    ) -> Option<Rect> {
        let bounds = scope.filtered_bounds()?;
        let spread = scope.spread() * world.stretch();
        clipped.show(
            Extent::from(bounds)
                .mapped(world)
                .outset(spread + self.pixel),
        )
    }

    fn record_node(&mut self, key: NodeKey, painted: PaintedNode, propagated: Option<&mut bool>) {
        let placed = self.scene.placed(key);
        let changed = match self.records.entry(key) {
            Entry::Occupied(mut existing) => {
                let record = existing.get_mut();
                let changed =
                    self.scope.changed || record.placed != placed || record.painted != painted;
                record.presentation = self.presentation;
                if changed {
                    let shown = record.output();
                    let output = painted.output();
                    record.placed = placed;
                    record.painted = painted;
                    (shown.into_iter())
                        .chain(output)
                        .for_each(|r| add(&mut self.damage, r));
                }
                changed
            }
            Entry::Vacant(vacant) => {
                let record = vacant.insert(Record {
                    placed,
                    painted,
                    presentation: self.presentation,
                });
                if let Some(output) = record.output() {
                    add(&mut self.damage, output);
                }
                true
            }
        };
        if let Some(slot) = propagated {
            *slot = changed;
        }
    }

    fn visit_branch(
        &mut self,
        key: NodeKey,
        painted: PaintedNode,
        enclosed: Enclosing,
    ) -> Enclosing {
        let mut inside = enclosed;
        self.record_node(key, painted, Some(&mut inside.changed));
        std::mem::replace(&mut self.scope, inside)
    }
}

impl<'p> PaintVisitor<'p> for Pass<'_> {
    type Saved = Enclosing;

    fn group(&mut self, key: NodeKey, values: GroupValues, world: Affine) -> Enclosing {
        let clipped = (values.clip).map_or(self.scope, |clip| {
            self.scope.within(clip.rect, Dp::ZERO, world)
        });
        let scope = values.scope.as_deref();
        let output = scope.and_then(|scope| self.filtered_output(clipped, scope, world));
        let enclosed = scope.map_or(clipped, |scope| {
            clipped.within(scope.visible_area(), scope.spread(), world)
        });
        let painted = PaintedNode::Group { values, output };
        self.visit_branch(key, painted, enclosed)
    }

    fn graft(&mut self, key: NodeKey, namespace: NamespaceId) -> Enclosing {
        let painted = PaintedNode::Graft(namespace);
        self.visit_branch(key, painted, self.scope)
    }

    fn leaf(&mut self, leaf: PlacedLeaf<'p>) {
        let output = painted_extent(leaf.content).and_then(|extent| {
            self.scope
                .show(extent.mapped(leaf.world).outset(self.pixel))
        });
        let painted = PaintedNode::Leaf {
            generation: leaf.content.generation(),
            output,
        };
        self.record_node(leaf.key, painted, None);
    }

    fn exit(&mut self, saved: Enclosing) {
        self.scope = saved;
    }
}

impl Enclosing {
    fn within(self, area: Rect, spread: Dp, world: Affine) -> Self {
        let area = Extent::from(area).mapped(world);
        let spread = spread * world.stretch();
        let reach = self.reach + spread;
        Self {
            contributing: (self.contributing)
                .and_then(|contributing| area.within(contributing.outset(spread))),
            visible: (self.visible).and_then(|visible| area.outset(reach).within(visible)),
            reach,
            ..self
        }
    }

    fn show(self, painted: Extent) -> Option<Rect> {
        let contributed = painted.within(self.contributing?)?;
        contributed.outset(self.reach).intersection(self.visible?)
    }
}

impl PaintedNode {
    fn output(&self) -> Option<Rect> {
        match *self {
            Self::Group { output, .. } | Self::Leaf { output, .. } => output,
            Self::Graft(_) => None,
        }
    }
}

impl Record {
    fn output(&self) -> Option<Rect> {
        self.painted.output()
    }
}

fn painted_extent(content: LeafContent<'_>) -> Option<Extent> {
    match content {
        LeafContent::Packet(packet) => packet.footprint().output,
        LeafContent::Image(image) => Some(image.destination().into()),
        LeafContent::Stream(stream) => Some(stream.destination().into()),
    }
}

fn add(damage: &mut Option<Rect>, r: Rect) {
    *damage = Some(damage.map_or(r, |old| old.union(r)));
}

fn whole(damage: Rect, viewport: Rect) -> Option<Rect> {
    let (x, y) = (damage.x.floor(), damage.y.floor());
    let right = (damage.x + damage.width).ceil();
    let bottom = (damage.y + damage.height).ceil();
    Rect::new(x, y, right - x, bottom - y).intersection(viewport)
}
