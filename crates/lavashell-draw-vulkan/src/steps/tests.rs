// SPDX-License-Identifier: GPL-3.0-only
use super::fixtures::{backdrop, blended, composite, copy_of, fades, range, reading, sight};
use super::{GeometryRun, PassClear, PassStart, Step};

fn geometry(start: Option<PassStart>, runs: Vec<GeometryRun>) -> Step {
    Step::Geometry {
        target: 0,
        start,
        runs,
    }
}

#[test]
fn a_pass_that_starts_from_the_target_below_copies_once_and_a_cleared_pass_copies_nothing() {
    let cleared = PassStart::Clear(PassClear {
        color: [0.0; 4],
        range: range(),
    });
    assert_eq!(copy_of().copy_passes(), 1);
    assert_eq!(geometry(Some(cleared), Vec::new()).copy_passes(), 0);
}

#[test]
fn every_draw_that_reads_the_destination_copies_it_once() {
    let runs = vec![
        GeometryRun::Draw(blended()),
        GeometryRun::Draw(reading()),
        GeometryRun::Draw(reading()),
    ];
    assert_eq!(geometry(None, runs).copy_passes(), 2);
}

#[test]
fn a_program_copies_what_lies_below_each_fade_and_once_for_each_run_that_reads_the_destination() {
    let unfaded = GeometryRun::Program {
        sight: sight(Vec::new(), Some(reading())),
        runs: vec![reading(), blended()],
    };
    let faded = GeometryRun::Program {
        sight: sight(fades([reading(), blended()]), None),
        runs: Vec::new(),
    };
    assert_eq!(
        geometry(None, vec![unfaded.clone()]).copy_passes(),
        1 + 1 + 1
    );
    assert_eq!(geometry(None, vec![faded.clone()]).copy_passes(), 2 + 1);
    assert_eq!(geometry(None, vec![unfaded, faded]).copy_passes(), 3 + 3);
}

#[test]
fn a_backdrop_copies_what_lies_below_each_fade_and_once_for_each_run_that_reads_the_destination() {
    assert_eq!(backdrop(Vec::new(), blended()).copy_passes(), 1);
    let read_through = fades([reading(), blended(), blended()]);
    assert_eq!(backdrop(read_through, reading()).copy_passes(), 3 + 1 + 1);
}

#[test]
fn a_filtered_composite_copies_the_layer_and_once_for_each_run_that_reads_the_destination() {
    assert_eq!(composite(None, blended()).copy_passes(), 0);
    assert_eq!(composite(None, reading()).copy_passes(), 1);
    assert_eq!(composite(Some(blended()), blended()).copy_passes(), 1);
    assert_eq!(
        composite(Some(reading()), reading()).copy_passes(),
        1 + 1 + 1
    );
}
