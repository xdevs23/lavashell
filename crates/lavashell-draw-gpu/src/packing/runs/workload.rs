// SPDX-License-Identifier: GPL-3.0-only
use super::super::drawn_quads::DrawnQuads;
use super::PieceSource;
use super::coalesce::{is_axis_coalescible, is_solid_shape};
use crate::frame_inputs::ExternalSamplingKey;
use crate::steps::Shading;
use crate::workload::{DrawnShading, WorkloadTracker};
use lavashell_draw::PixelExtent;
use lavashell_draw_shaders::{BlendRoute, Partition, ShaderFeature, ShaderFeatures};
use lavashell_enum_values::FlagSet;

#[derive(Debug)]
pub(super) struct WorkloadPiece {
    needs: ShaderFeatures,
    drawn: DrawnQuads,
}

pub(super) struct AdjacentWorkload<'pass, Sampling> {
    partition: &'pass Partition,
    workload: Option<&'pass mut WorkloadTracker>,
    earlier: Option<(BlendRoute, PieceSource<Sampling>, ShaderFeatures)>,
}

fn should_count_adjacent<Sampling>(
    partition: &Partition,
    route: BlendRoute,
    source: &PieceSource<Sampling>,
    earlier_needs: ShaderFeatures,
    later_needs: ShaderFeatures,
) -> bool {
    let coalesced_axis_shape = !route.reads_destination()
        && is_solid_shape(source)
        && is_axis_coalescible(partition.group_of(earlier_needs))
        && is_axis_coalescible(partition.group_of(later_needs))
        && is_axis_coalescible(partition.group_of(earlier_needs.union(later_needs)));
    !coalesced_axis_shape
}

impl<'pass, Sampling: ExternalSamplingKey> AdjacentWorkload<'pass, Sampling> {
    pub(super) fn new(
        partition: &'pass Partition,
        workload: Option<&'pass mut WorkloadTracker>,
    ) -> Self {
        Self {
            partition,
            workload,
            earlier: None,
        }
    }

    pub(super) fn reset(&mut self) {
        self.earlier = None;
    }

    pub(super) fn track(
        &mut self,
        route: BlendRoute,
        source: &PieceSource<Sampling>,
        needs: ShaderFeatures,
        drawn: &DrawnQuads,
        shading: Shading<Sampling>,
    ) -> Option<WorkloadPiece> {
        let workload = self.workload.as_deref_mut()?;
        let Shading::Built(..) = shading else {
            self.earlier = None;
            return None;
        };
        if let Some((earlier_route, earlier_source, earlier_needs)) = &self.earlier
            && *earlier_route == route
            && earlier_source == source
            && should_count_adjacent(self.partition, route, source, *earlier_needs, needs)
        {
            workload.count_adjacent(*earlier_needs, needs);
        }
        self.earlier = Some((route, source.clone(), needs));
        Some(WorkloadPiece {
            needs,
            drawn: drawn.clone(),
        })
    }
}

pub(super) fn record_run_workload<Sampling>(
    workload: &mut WorkloadTracker,
    extent: PixelExtent,
    route: BlendRoute,
    shading: &Shading<Sampling>,
    promoted_to_axis: bool,
    pieces: &[WorkloadPiece],
) {
    let &Shading::Built(brushing, ..) = shading else {
        return;
    };
    let axis_needs = ShaderFeatures::new([ShaderFeature::AxisRounded]);
    for piece in pieces {
        let needs = if promoted_to_axis {
            axis_needs
        } else {
            piece.needs
        };
        let run_shading = DrawnShading {
            brushing,
            route,
            needs,
        };
        let rects = piece.drawn.as_slice();
        if rects.is_empty() {
            workload.count_drawn(run_shading, None);
        } else {
            for &rect in rects {
                let pixels = rect.pixel_range(extent);
                workload.count_drawn(run_shading, pixels.as_ref());
            }
        }
    }
}
