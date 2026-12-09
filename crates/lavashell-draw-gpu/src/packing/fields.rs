// SPDX-License-Identifier: GPL-3.0-only
use super::field_tiles::{FieldNode, FieldTiles, bin_members_into_tiles};
use super::needs::PieceNeeds;
use super::{Packing, entry_count};
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::word_space::{narrow_to_f32, rect_edges};
use lavashell_draw::{
    ExactMemberArea, FieldArea, FieldMember, FieldShape, LoweredMember, PixelRect, RoundedBox,
};
use lavashell_draw_shaders::ShaderFeature;
use lavashell_draw_shaders::records::{FieldHeaderRecord, FieldMemberRecord, Words};
use lavashell_draw_shaders::shader_codes::{
    FieldAreaKind, FieldMemberKind, FieldNodeKind, MemberAreaKind, ShaderCode,
};

const MEMBERS_IN_A_LIST_WORD: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PackedField {
    pub(super) at: u32,
    pub(super) needs: PieceNeeds,
}

#[derive(Clone, Copy)]
enum FlatNode {
    Leaf { list: usize, count: usize },
    Split { children: usize },
}

#[derive(Default)]
struct FlatTiles {
    roots: Vec<usize>,
    nodes: Vec<FlatNode>,
    lists: Vec<Words>,
    empty_leaf: Option<usize>,
}

fn box_floats(shape: RoundedBox) -> Result<[[f32; 4]; 2], GpuDrawError> {
    let ([x, y], [width, height]) = (shape.origin(), shape.size());
    Ok([
        narrow_to_f32([x, y, width, height])?,
        narrow_to_f32(shape.radii())?,
    ])
}

impl FlatTiles {
    fn of(tiles: &FieldTiles) -> Self {
        let mut flat = Self::default();
        for tile in &tiles.tiles {
            let root = flat.place_root(tile);
            flat.roots.push(root);
        }
        flat
    }

    fn place_root(&mut self, node: &FieldNode) -> usize {
        if let FieldNode::Leaf(members) = node
            && members.is_empty()
            && let Some(shared) = self.empty_leaf
        {
            return shared;
        }
        let at = self.nodes.len();
        self.nodes.push(FlatNode::Split { children: 0 });
        self.nodes[at] = self.flattened(node);
        if matches!(node, FieldNode::Leaf(members) if members.is_empty()) {
            self.empty_leaf = Some(at);
        }
        at
    }

    fn flattened(&mut self, node: &FieldNode) -> FlatNode {
        match node {
            FieldNode::Leaf(members) => {
                let list = self.lists.len();
                self.lists
                    .extend(members.chunks(MEMBERS_IN_A_LIST_WORD).map(|chunk| {
                        let mut word = [0; 4];
                        word[..chunk.len()].copy_from_slice(chunk);
                        word
                    }));
                FlatNode::Leaf {
                    list,
                    count: members.len(),
                }
            }
            FieldNode::Split(children) => {
                let first = self.nodes.len();
                self.nodes
                    .extend(children.iter().map(|_| FlatNode::Split { children: 0 }));
                for (at, child) in (first..).zip(children.iter()) {
                    self.nodes[at] = self.flattened(child);
                }
                FlatNode::Split { children: first }
            }
        }
    }

    fn node_words(&self, lists_at: u32, nodes_at: u32) -> Result<Vec<Words>, GpuDrawError> {
        (self.nodes.iter())
            .map(|node| {
                Ok(match *node {
                    FlatNode::Leaf { list, count } => [
                        FieldNodeKind::Leaf.code(),
                        lists_at + entry_count(list)?,
                        entry_count(count)?,
                        0,
                    ],
                    FlatNode::Split { children } => [
                        FieldNodeKind::Split.code(),
                        nodes_at + entry_count(children)?,
                        0,
                        0,
                    ],
                })
            })
            .collect()
    }
}

fn area_words(area: FieldArea) -> Result<(Words, [f32; 4]), GpuDrawError> {
    Ok(match area {
        FieldArea::Below(level) => (
            [FieldAreaKind::Below.code(), 0, 0, 0],
            narrow_to_f32([level.get(), level.get(), 0.0, 0.0])?,
        ),
        FieldArea::Between(band) => (
            [FieldAreaKind::Between.code(), 0, 0, 0],
            narrow_to_f32([band.inner().get(), band.outer().get(), 0.0, 0.0])?,
        ),
    })
}

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    pub(super) fn field(
        &mut self,
        shape: &FieldShape,
        queried: PixelRect,
    ) -> Result<PackedField, GpuDrawError> {
        let empty = self.rings(&[])?;
        let mut needs = PieceNeeds::regions(ShaderFeature::Fields, 1);
        let members = (shape.field().members().zip(shape.members()))
            .map(|(member, lowered)| {
                let (record, member_needs) = self.member_record(member, lowered)?;
                needs = needs.and(member_needs);
                Ok(record)
            })
            .collect::<Result<Vec<_>, GpuDrawError>>()?;
        let reaches = (0..).zip(shape.members().iter().map(LoweredMember::reach));
        let tiles = bin_members_into_tiles(reaches, queried.intersect(shape.reached()));
        let flat = FlatTiles::of(&tiles);
        let lists_at = self.range().words.next()?;
        (self.range().words).append(flat.lists.iter().copied())?;
        let nodes_at = self.range().words.next()?;
        let nodes = flat.node_words(lists_at, nodes_at)?;
        self.range().words.append(nodes)?;
        let [origin_x, origin_y] = tiles.origin;
        let [m0, m1, m2, m3, m4, m5] = shape.local_from_device().matrix();
        let (area, levels) = area_words(shape.area())?;
        let extent = shape.field().extent();
        let header = FieldHeaderRecord {
            counts: [
                entry_count(members.len())?,
                entry_count(tiles.columns)?,
                entry_count(tiles.rows)?,
                empty,
            ],
            grid_blend: narrow_to_f32([origin_x, origin_y, shape.field().blend(), 0.0])?,
            area,
            levels,
            x_row: narrow_to_f32([m0, m2, m4, 0.0])?,
            y_row: narrow_to_f32([m1, m3, m5, 0.0])?,
            extent: narrow_to_f32([
                extent.min_x(),
                extent.min_y(),
                extent.width(),
                extent.height(),
            ])?,
            bounds: narrow_to_f32(rect_edges(shape.bounds()))?,
        };
        let at = self.range().words.push(&header)?;
        for member in &members {
            self.range().words.append_record(member)?;
        }
        let roots = (flat.roots.iter())
            .map(|&root| Ok([nodes_at + entry_count(root)?, 0, 0, 0]))
            .collect::<Result<Vec<Words>, GpuDrawError>>()?;
        self.range().words.append(roots)?;
        Ok(PackedField { at, needs })
    }

    fn member_record(
        &mut self,
        member: &FieldMember,
        lowered: &LoweredMember,
    ) -> Result<(FieldMemberRecord, PieceNeeds), GpuDrawError> {
        let (area, needs) = match lowered.exact() {
            None => (
                [MemberAreaKind::Blended.code(), 0, 0, 0],
                PieceNeeds::default(),
            ),
            Some(ExactMemberArea::Rings(rings)) => (
                [MemberAreaKind::Outline.code(), self.rings(rings)?, 0, 0],
                PieceNeeds::default(),
            ),
            Some(ExactMemberArea::Polygon(polygon)) => (
                [
                    MemberAreaKind::Polygon.code(),
                    self.path(polygon)?,
                    polygon.rule().code(),
                    0,
                ],
                PieceNeeds::feature(ShaderFeature::Paths),
            ),
        };
        let reach = lowered.reach().edges();
        let record =
            |kind: Words, [shape, radii]: [[f32; 4]; 2], [hole, hole_radii]: [[f32; 4]; 2]| {
                FieldMemberRecord {
                    reach,
                    kind,
                    area,
                    shape,
                    radii,
                    hole,
                    hole_radii,
                }
            };
        let unused = [[0.0; 4]; 2];
        let record = match member {
            FieldMember::Rounded(shape) => record(
                [FieldMemberKind::Rounded.code(), 0, 0, 0],
                box_floats(*shape)?,
                unused,
            ),
            FieldMember::Hollow { outer, hole } => record(
                [FieldMemberKind::Hollow.code(), 0, 0, 0],
                box_floats(*outer)?,
                box_floats(*hole)?,
            ),
            FieldMember::Contour(contour) => {
                let segments_at = self.range().words.next()?;
                let segments = (contour.outward_segments().iter())
                    .map(|segment| {
                        let ([x0, y0], [x1, y1]) = (segment.start(), segment.end());
                        Ok(narrow_to_f32([x0, y0, x1, y1])?.map(f32::to_bits))
                    })
                    .collect::<Result<Vec<Words>, GpuDrawError>>()?;
                let count = entry_count(segments.len())?;
                self.range().words.append(segments)?;
                record(
                    [FieldMemberKind::Contour.code(), segments_at, count, 0],
                    unused,
                    unused,
                )
            }
        };
        Ok((record, needs))
    }
}
