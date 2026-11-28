// SPDX-License-Identifier: GPL-3.0-only
use super::{Packing, entry_count};
use crate::records::{
    CountedRecordHeader, OutlinePieceRecord, Words, floats, push_record, rect_edges, word_index,
};
use lavashell_draw::{ClipStack, ConvexOutline, DrawError, OutlineEdge, PathShape, ShapeId};

impl Packing<'_> {
    pub(super) fn outline(&mut self, id: ShapeId) -> Result<u32, DrawError> {
        if let Some(at) = self.data.outline_at.get(&id) {
            return Ok(*at);
        }
        let outline = ConvexOutline::of(self.shapes.shape(id));
        let pieces = (outline.pieces().iter())
            .map(|piece| {
                let (low, high) = piece.rows();
                let (side, x, tail) = match piece.edge() {
                    OutlineEdge::Line(line) => {
                        let (x, y) = line.point();
                        (0.0, x, [y, line.dx_dy(), 0.0, 0.0])
                    }
                    OutlineEdge::Ellipse(branch) => {
                        let (center_x, center_y) = branch.center();
                        (
                            branch.side().sign(),
                            center_x,
                            [center_y, branch.slope(), branch.width(), branch.reach()],
                        )
                    }
                };
                Ok(OutlinePieceRecord {
                    rows_side_x: floats([low, high, side, x])?,
                    tail: floats(tail)?,
                })
            })
            .collect::<Result<Vec<_>, DrawError>>()?;
        let header = CountedRecordHeader {
            bounds: floats(rect_edges(outline.bounds()))?,
            count: [entry_count(pieces.len())?, 0, 0, 0],
        };
        let at = push_record(&mut self.data.outlines, &header)?;
        for piece in &pieces {
            let _after_the_header: u32 = push_record(&mut self.data.outlines, piece)?;
        }
        let _first_outline_of_shape = self.data.outline_at.insert(id, at);
        Ok(at)
    }

    pub(super) fn clip(
        &mut self,
        clip: Option<ClipStack>,
    ) -> Result<([u32; 4], [f32; 4]), DrawError> {
        let Some(clip) = clip else {
            return Ok(([0; 4], [0.0; 4]));
        };
        let at = if let Some(at) = self.data.clips_at.get(&clip) {
            *at
        } else {
            let outlines = (clip.shape_ids())
                .map(|id| self.outline(id))
                .collect::<Result<Vec<_>, _>>()?;
            let entries: Vec<Words> = (outlines.into_iter())
                .map(|outline| [outline, 0, 0, 0])
                .collect();
            let at = word_index(self.data.outlines.len())?;
            self.data.outlines.extend(entries);
            let _first_list_of_clip = self.data.clips_at.insert(clip, at);
            at
        };
        Ok((
            [at, entry_count(clip.shape_ids().len())?, 1, 0],
            floats(rect_edges(clip.bounds()))?,
        ))
    }

    pub(super) fn path(&mut self, path: &PathShape) -> Result<u32, DrawError> {
        let segments = path.segments();
        let header = CountedRecordHeader {
            bounds: floats(rect_edges(path.bounds()))?,
            count: [entry_count(segments.len())?, 0, 0, 0],
        };
        let at = push_record(&mut self.data.outlines, &header)?;
        for segment in segments {
            let ([x0, y0], [x1, y1]) = (segment.start(), segment.end());
            let _after_the_header: u32 =
                push_record(&mut self.data.outlines, &floats([x0, y0, x1, y1])?)?;
        }
        Ok(at)
    }
}
