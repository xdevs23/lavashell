// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::workload::DrawnShading;
use lavashell_draw::{BlendMode, PixelRange};
use lavashell_draw_shaders::ShaderFeature::{Clips, Crossings, Edges, Gradient, Paths, Shadow};
use lavashell_draw_shaders::{BlendRoute, Brushing};
use lavashell_enum_values::FlagSet;

const PROBE_PIXELS: u64 = 1_000_000;

fn table(
    drawing: impl Fn(MenuGroup, MenuGroup) -> Duration,
    switching: Duration,
) -> Result<CostTable, std::num::TryFromIntError> {
    let mut table = CostTable::new(NonZeroU64::try_from(PROBE_PIXELS)?);
    for group in MenuGroup::ALL {
        for class in MenuGroup::ALL {
            if group.group().serves(class.group().features()) {
                table.set_drawing(group, class, drawing(group, class));
            }
        }
        if group != MenuGroup::Full {
            table.set_switching(group, switching);
        }
    }
    Ok(table)
}

fn drawn(workload: &mut WorkloadTracker, needs: ShaderFeatures, side: u32) {
    let shading = DrawnShading {
        brushing: Brushing::Shape,
        route: BlendRoute::SingleSource(BlendMode::SrcOver),
        needs,
    };
    let pixels = PixelRange {
        columns: 0..side,
        rows: 0..side,
    };
    workload.count_drawn(shading, Some(&pixels));
}

fn rects() -> ShaderFeatures {
    ShaderFeatures::default()
}

fn curves() -> ShaderFeatures {
    ShaderFeatures::new([Edges])
}

fn shadows() -> ShaderFeatures {
    ShaderFeatures::new([Edges, Shadow])
}

fn full_only() -> ShaderFeatures {
    ShaderFeatures::new([Edges, Crossings, Paths, Gradient])
}

fn mixed_workload() -> WorkloadTracker {
    let mut workload = WorkloadTracker::default();
    drawn(&mut workload, rects(), 1000);
    drawn(&mut workload, curves(), 700);
    drawn(&mut workload, shadows(), 400);
    drawn(&mut workload, full_only(), 300);
    for _ in 0..200 {
        workload.count_adjacent(rects(), curves());
    }
    for _ in 0..100 {
        workload.count_adjacent(curves(), full_only());
    }
    workload
}

#[test]
fn a_device_drawing_every_group_at_one_cost_keeps_the_full_group_alone()
-> Result<(), std::num::TryFromIntError> {
    let flat = table(|_, _| Duration::from_millis(1), Duration::from_micros(50))?;
    assert_eq!(
        flat.cheaper_partition(&Partition::full(), &mixed_workload()),
        None
    );
    Ok(())
}

#[test]
fn a_device_drawing_smaller_groups_much_faster_splits_them_off()
-> Result<(), std::num::TryFromIntError> {
    let steep = table(
        |group, _| match group {
            MenuGroup::Rects => Duration::from_micros(100),
            MenuGroup::PartialRects => Duration::from_micros(125),
            MenuGroup::AxisRounded => Duration::from_micros(150),
            MenuGroup::PureShadows | MenuGroup::RectGradients => Duration::from_micros(200),
            MenuGroup::Curves => Duration::from_micros(250),
            MenuGroup::Shadows | MenuGroup::Gradients | MenuGroup::Fields => {
                Duration::from_micros(400)
            }
            MenuGroup::Clipped => Duration::from_micros(600),
            MenuGroup::Paths | MenuGroup::ClippedGradients => Duration::from_micros(700),
            MenuGroup::Full => Duration::from_millis(1),
        },
        Duration::from_nanos(100),
    )?;
    let chosen = steep.cheaper_partition(&Partition::full(), &mixed_workload());
    let menus = chosen.map(|partition| {
        [rects(), curves(), shadows(), full_only()].map(|needs| partition.menu_of(needs))
    });
    assert_eq!(
        menus,
        Some([
            MenuGroup::Rects,
            MenuGroup::Curves,
            MenuGroup::Shadows,
            MenuGroup::Full
        ])
    );
    Ok(())
}

#[test]
fn a_partition_saving_less_than_five_percent_of_the_modelled_cost_is_not_taken()
-> Result<(), std::num::TryFromIntError> {
    let mut workload = WorkloadTracker::default();
    drawn(&mut workload, rects(), 1000);
    let saving = |rects_cost: u64| -> Result<Option<Partition>, std::num::TryFromIntError> {
        let rects_cheaper = table(
            |group, _| match group {
                MenuGroup::Rects => Duration::from_micros(rects_cost),
                MenuGroup::PartialRects
                | MenuGroup::AxisRounded
                | MenuGroup::PureShadows
                | MenuGroup::RectGradients
                | MenuGroup::Curves
                | MenuGroup::Shadows
                | MenuGroup::Gradients
                | MenuGroup::Fields
                | MenuGroup::Clipped
                | MenuGroup::Paths
                | MenuGroup::ClippedGradients
                | MenuGroup::Full => Duration::from_micros(1000),
            },
            Duration::ZERO,
        )?;
        Ok(rects_cheaper.cheaper_partition(&Partition::full(), &workload))
    };
    assert_eq!(saving(970)?, None);
    let taken = saving(940)?.map(|partition| partition.menu_of(rects()));
    assert_eq!(taken, Some(MenuGroup::Rects));
    Ok(())
}

#[test]
fn the_modelled_cost_scales_measured_time_by_drawn_pixels_and_adds_a_switch_per_adjacent_pair()
-> Result<(), std::num::TryFromIntError> {
    let costs = table(
        |_, _| Duration::from_micros(1000),
        Duration::from_micros(30),
    )?;
    let mut workload = WorkloadTracker::default();
    drawn(&mut workload, rects(), 500);
    drawn(&mut workload, curves(), 500);
    for _ in 0..4 {
        workload.count_adjacent(rects(), curves());
    }
    let split = costs.partition(MenuGroups::new([MenuGroup::Rects]));
    let drawing = 2 * 250_000 * 1_000_000 / u128::from(PROBE_PIXELS);
    assert_eq!(costs.modelled_cost(&split, &workload), drawing + 4 * 30_000);
    assert_eq!(costs.modelled_cost(&Partition::full(), &workload), drawing);
    Ok(())
}

#[test]
fn pixels_only_the_full_group_serves_count_towards_the_cost_a_partition_has_to_save()
-> Result<(), std::num::TryFromIntError> {
    let rects_cheaper = table(
        |group, _| match group {
            MenuGroup::Rects => Duration::from_micros(940),
            MenuGroup::PartialRects
            | MenuGroup::AxisRounded
            | MenuGroup::PureShadows
            | MenuGroup::RectGradients
            | MenuGroup::Curves
            | MenuGroup::Shadows
            | MenuGroup::Gradients
            | MenuGroup::Fields
            | MenuGroup::Clipped
            | MenuGroup::Paths
            | MenuGroup::ClippedGradients
            | MenuGroup::Full => Duration::from_micros(1000),
        },
        Duration::ZERO,
    )?;
    let mut workload = WorkloadTracker::default();
    drawn(&mut workload, rects(), 1000);
    drawn(&mut workload, full_only(), 1000);
    assert_eq!(
        rects_cheaper.cheaper_partition(&Partition::full(), &workload),
        None
    );
    Ok(())
}

#[test]
fn cheaper_paths_and_clipped_gradients_split_off_from_the_full_group()
-> Result<(), std::num::TryFromIntError> {
    let paths_needs = ShaderFeatures::new([Edges, Crossings, Paths]);
    let clipped_gradient_needs = ShaderFeatures::new([Edges, Clips, Crossings, Gradient]);
    let costs = table(
        |group, _| match group {
            MenuGroup::Paths => Duration::from_micros(300),
            MenuGroup::ClippedGradients => Duration::from_micros(350),
            MenuGroup::Rects
            | MenuGroup::PartialRects
            | MenuGroup::AxisRounded
            | MenuGroup::PureShadows
            | MenuGroup::RectGradients
            | MenuGroup::Curves
            | MenuGroup::Shadows
            | MenuGroup::Gradients
            | MenuGroup::Fields
            | MenuGroup::Clipped
            | MenuGroup::Full => Duration::from_millis(1),
        },
        Duration::from_nanos(100),
    )?;
    let mut workload = WorkloadTracker::default();
    drawn(&mut workload, paths_needs, 800);
    drawn(&mut workload, clipped_gradient_needs, 800);
    drawn(&mut workload, full_only(), 300);
    let chosen = costs.cheaper_partition(&Partition::full(), &workload);
    let menus = chosen.map(|partition| {
        [paths_needs, clipped_gradient_needs, full_only()].map(|needs| partition.menu_of(needs))
    });
    assert_eq!(
        menus,
        Some([
            MenuGroup::Paths,
            MenuGroup::ClippedGradients,
            MenuGroup::Full,
        ])
    );
    Ok(())
}
