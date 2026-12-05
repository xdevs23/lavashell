// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn replaced_after(shown_frames: u64) -> DeviceReplacements {
    let mut replacements = DeviceReplacements::default();
    for _ in 0..shown_frames {
        replacements.count_shown_frame();
    }
    replacements.record_replacement();
    replacements
}

fn showing(mut replacements: DeviceReplacements, shown_frames: u64) -> DeviceReplacements {
    for _ in 0..shown_frames {
        replacements.count_shown_frame();
    }
    replacements
}

#[test]
fn a_replacement_that_showed_a_healthy_streak_is_replaceable_however_long_the_lost_device_lived() {
    let replacements = showing(replaced_after(1_000), 100);
    assert!(replacements.may_replace().is_ok());
}

#[test]
fn a_replacement_lost_within_a_healthy_streak_after_a_long_lived_device_is_not_replaceable() {
    let replacements = showing(
        replaced_after(10_000),
        SHOWN_FRAMES_PROVING_A_HEALTHY_DEVICE,
    );
    assert!(matches!(
        replacements.may_replace(),
        Err(DeviceNotReplaceable {
            shown_on_the_lost_device: SHOWN_FRAMES_PROVING_A_HEALTHY_DEVICE,
            shown_frames_it_had_to_exceed: SHOWN_FRAMES_PROVING_A_HEALTHY_DEVICE,
        })
    ));
    assert!(showing(replacements, 1).may_replace().is_ok());
}
