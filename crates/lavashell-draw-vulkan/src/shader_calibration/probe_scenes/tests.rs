// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn class_probe_size_widens_to_probe_side_before_doubling_layers() {
    let steps: Vec<_> = std::iter::successors(Some(ProbeSize::INITIAL), |size| size.grown())
        .take(5)
        .collect();
    assert_eq!(
        steps,
        [
            ProbeSize {
                class_side: 64,
                layers: 1,
            },
            ProbeSize {
                class_side: 128,
                layers: 1,
            },
            ProbeSize {
                class_side: PROBE_SIDE,
                layers: 1,
            },
            ProbeSize {
                class_side: PROBE_SIDE,
                layers: 2,
            },
            ProbeSize {
                class_side: PROBE_SIDE,
                layers: 4,
            },
        ]
    );
}

#[test]
fn staircase_probe_size_starts_at_full_side_and_doubles_layers() {
    let steps: Vec<_> =
        std::iter::successors(Some(ProbeSize::INITIAL_STAIRCASE), |size| size.grown())
            .take(4)
            .collect();
    assert_eq!(
        steps,
        [
            ProbeSize {
                class_side: PROBE_SIDE,
                layers: 1,
            },
            ProbeSize {
                class_side: PROBE_SIDE,
                layers: 2,
            },
            ProbeSize {
                class_side: PROBE_SIDE,
                layers: 4,
            },
            ProbeSize {
                class_side: PROBE_SIDE,
                layers: 8,
            },
        ]
    );
}

#[test]
fn growing_stops_when_doubling_layers_would_overflow() {
    let largest_power_of_two = ProbeSize {
        class_side: PROBE_SIDE,
        layers: 1_u32 << (u32::BITS - 1),
    };
    assert_eq!(largest_power_of_two.grown(), None);
}

#[test]
fn clear_and_all_class_and_staircase_scenes_plan_at_their_initial_sizes() -> Result<(), DrawError> {
    drop(ProbeScene::Clear.plan(ProbeSize::initial_for(ProbeScene::Clear))?);
    for class in MenuGroup::ALL {
        let class_scene = ProbeScene::Class(class);
        drop(class_scene.plan(ProbeSize::initial_for(class_scene))?);
        if class != MenuGroup::Full {
            let stair_scene = ProbeScene::Staircase(class);
            drop(stair_scene.plan(ProbeSize::initial_for(stair_scene))?);
        }
    }
    Ok(())
}
