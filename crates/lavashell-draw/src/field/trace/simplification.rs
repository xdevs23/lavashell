// SPDX-License-Identifier: GPL-3.0-only
use super::length_between;
use crate::geometry::VectorPoint;
use crate::path::FlatSegment;

const fn coordinates(point: VectorPoint) -> [f64; 2] {
    [point.x(), point.y()]
}

fn distance_from_chord(point: VectorPoint, chord: FlatSegment) -> f64 {
    let point = coordinates(point);
    length_between(point, chord.nearest_to(point))
}

pub(super) fn simplified(points: &[VectorPoint], tolerance: f64) -> Vec<VectorPoint> {
    let count = points.len();
    if count <= 3 {
        return points.to_vec();
    }
    let at = |index: usize| points[index % count];
    let farthest_from = |origin: VectorPoint| {
        let length_to = |index: usize| length_between(coordinates(origin), coordinates(at(index)));
        (1..count).fold(0, |farthest, index| {
            if length_to(index) > length_to(farthest) {
                index
            } else {
                farthest
            }
        })
    };
    let first = farthest_from(points[0]);
    let second = farthest_from(at(first));
    let (start, end) = (first.min(second), first.max(second));
    let mut kept = vec![false; count];
    kept[start] = true;
    kept[end] = true;
    let mut spans = vec![(start, end), (end, start + count)];
    while let Some((from, to)) = spans.pop() {
        let chord = FlatSegment::between(at(from), at(to));
        let farthest = (from + 1..to)
            .map(|index| (index, distance_from_chord(at(index), chord)))
            .max_by(|(_, one), (_, other)| one.total_cmp(other));
        if let Some((index, distance)) = farthest
            && distance > tolerance
        {
            kept[index % count] = true;
            spans.extend([(from, index), (index, to)]);
        }
    }
    let outline: Vec<VectorPoint> = (points.iter().zip(kept))
        .filter_map(|(&point, kept)| kept.then_some(point))
        .collect();
    if outline.len() < 3 {
        points.to_vec()
    } else {
        outline
    }
}
