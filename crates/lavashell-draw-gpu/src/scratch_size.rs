// SPDX-License-Identifier: GPL-3.0-only
use crate::pass_constants::BlurScale;
use crate::steps::{BlurJob, Step};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShelfAxis {
    Rows,
    Columns,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shelf {
    start: usize,
    end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScratchShelves {
    axis: ShelfAxis,
    shelves: Vec<Shelf>,
    envelope: [u32; 2],
}

#[must_use]
pub(crate) const fn scratch_capacity(surface: [u32; 2], scale: Option<BlurScale>) -> [u32; 2] {
    match scale {
        None => surface,
        Some(scale) => scale.scaled_extent(surface),
    }
}

fn pack_axis(sizes: &[[u32; 2]], capacity: [u32; 2], axis: ShelfAxis) -> Option<ScratchShelves> {
    let (primary, secondary) = match axis {
        ShelfAxis::Rows => (0, 1),
        ShelfAxis::Columns => (1, 0),
    };
    let mut shelves = Vec::new();
    let mut shelf_start = 0;
    let mut cursor_primary = 0_u32;
    let mut shelf_thickness = 0_u32;
    let mut cursor_secondary = 0_u32;
    let mut max_primary = 0_u32;
    for (index, size) in sizes.iter().enumerate() {
        if size[primary] > capacity[primary] || size[secondary] > capacity[secondary] {
            return None;
        }
        let wraps = cursor_primary > 0
            && (cursor_primary.checked_add(size[primary]))
                .is_none_or(|end| end > capacity[primary]);
        if wraps {
            shelves.push(Shelf {
                start: shelf_start,
                end: index,
            });
            cursor_secondary = cursor_secondary.checked_add(shelf_thickness)?;
            shelf_start = index;
            cursor_primary = 0;
            shelf_thickness = 0;
        }
        cursor_primary = cursor_primary.checked_add(size[primary])?;
        shelf_thickness = shelf_thickness.max(size[secondary]);
        max_primary = max_primary.max(cursor_primary);
    }
    if !sizes.is_empty() {
        shelves.push(Shelf {
            start: shelf_start,
            end: sizes.len(),
        });
        cursor_secondary = cursor_secondary.checked_add(shelf_thickness)?;
    }
    if cursor_secondary > capacity[secondary] {
        return None;
    }
    let envelope = match axis {
        ShelfAxis::Rows => [max_primary, cursor_secondary],
        ShelfAxis::Columns => [cursor_secondary, max_primary],
    };
    Some(ScratchShelves {
        axis,
        shelves,
        envelope,
    })
}

fn envelope_area([width, height]: [u32; 2]) -> u64 {
    u64::from(width) * u64::from(height)
}

impl ScratchShelves {
    #[must_use]
    pub(crate) fn single(size: [u32; 2]) -> Self {
        Self {
            axis: ShelfAxis::Rows,
            shelves: vec![Shelf { start: 0, end: 1 }],
            envelope: size,
        }
    }

    #[must_use]
    pub(crate) fn pack(sizes: &[[u32; 2]], capacity: [u32; 2]) -> Option<Self> {
        let rows = pack_axis(sizes, capacity, ShelfAxis::Rows);
        let columns = pack_axis(sizes, capacity, ShelfAxis::Columns);
        match (rows, columns) {
            (Some(rows), Some(columns)) => {
                if envelope_area(columns.envelope) < envelope_area(rows.envelope) {
                    Some(columns)
                } else {
                    Some(rows)
                }
            }
            (Some(layout), None) | (None, Some(layout)) => Some(layout),
            (None, None) => None,
        }
    }

    #[must_use]
    pub(crate) const fn envelope(&self) -> [u32; 2] {
        self.envelope
    }

    #[must_use]
    pub(crate) fn origins(&self, sizes: &[[u32; 2]]) -> Vec<[u32; 2]> {
        let (primary, secondary) = match self.axis {
            ShelfAxis::Rows => (0, 1),
            ShelfAxis::Columns => (1, 0),
        };
        let mut origins = vec![[0, 0]; sizes.len()];
        let mut cursor_secondary = 0_u32;
        for shelf in &self.shelves {
            let mut cursor_primary = 0_u32;
            let mut thickness = 0_u32;
            for index in shelf.start..shelf.end {
                let size = sizes[index];
                origins[index] = match self.axis {
                    ShelfAxis::Rows => [cursor_primary, cursor_secondary],
                    ShelfAxis::Columns => [cursor_secondary, cursor_primary],
                };
                cursor_primary = cursor_primary.saturating_add(size[primary]);
                thickness = thickness.max(size[secondary]);
            }
            cursor_secondary = cursor_secondary.saturating_add(thickness);
        }
        origins
    }
}

#[must_use]
pub(crate) fn plan_blur_batch(jobs: &[&BlurJob], surface: [u32; 2]) -> Option<ScratchShelves> {
    let first = jobs.first()?;
    let first_convolve_2d = first.uses_convolve_2d();
    if jobs.iter().any(|job| {
        job.four_x_levels != first.four_x_levels
            || job.two_x_levels != first.two_x_levels
            || job.uses_convolve_2d() != first_convolve_2d
    }) {
        return None;
    }
    let sizes: Vec<[u32; 2]> = jobs.iter().map(|job| job.scratch_size()).collect();
    ScratchShelves::pack(
        &sizes,
        scratch_capacity(surface, first.final_upsample_scale()),
    )
}

fn max_extent(a: [u32; 2], b: [u32; 2]) -> [u32; 2] {
    [a[0].max(b[0]), a[1].max(b[1])]
}

fn step_scratch_size<Sampling>(step: &Step<Sampling>, surface: [u32; 2]) -> Option<[u32; 2]> {
    let single_blurs = step
        .blurs()
        .into_iter()
        .map(BlurJob::scratch_size)
        .reduce(max_extent);
    let Step::Backdrop { blurs, .. } = step else {
        return single_blurs;
    };
    if blurs.count() <= 1 {
        return single_blurs;
    }
    let jobs: Vec<&BlurJob> = blurs.iter().map(|backdrop| &backdrop.blur).collect();
    let batch = plan_blur_batch(&jobs, surface).map(|shelves| shelves.envelope());
    match (single_blurs, batch) {
        (Some(single), Some(batch)) => Some(max_extent(single, batch)),
        (Some(size), None) | (None, Some(size)) => Some(size),
        (None, None) => None,
    }
}

fn grown_scratch_side(needed: u32, surface: u32) -> u32 {
    needed
        .checked_next_power_of_two()
        .map_or(surface, |side| side.min(surface))
}

#[must_use]
pub(crate) fn grown_scratch_size<Sampling>(
    steps: &[Step<Sampling>],
    held: [u32; 2],
    surface: [u32; 2],
) -> Option<[u32; 2]> {
    let needed = (steps.iter())
        .filter_map(|step| step_scratch_size(step, surface))
        .reduce(max_extent)?;
    if needed
        .iter()
        .zip(held)
        .all(|(needed, held)| *needed <= held)
    {
        return None;
    }
    Some([0, 1].map(|axis| grown_scratch_side(needed[axis].max(held[axis]), surface[axis])))
}
