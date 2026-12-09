// SPDX-License-Identifier: GPL-3.0-only
use super::InstanceSpace;
use lavashell_test_draw_gpu::StandInSampling;

#[test]
fn released_blocks_are_reused_by_the_first_hole_that_fits_and_shrink_the_space_at_its_end() {
    let mut space = InstanceSpace::<StandInSampling, ()>::new(());
    let [first, second, third] = [2, 3, 4].map(|blocks| space.allocate(blocks));
    assert_eq!([first, second, third], [0, 2, 5]);
    space.release(second..second + 3);
    assert_eq!(space.allocate(2), second);
    let after_the_third = space.allocate(2);
    assert_eq!(after_the_third, third + 4);
    space.release(third..third + 4);
    assert_eq!(space.end(), after_the_third + 2);
    space.release(after_the_third..after_the_third + 2);
    assert_eq!(space.end(), second + 2);
}
