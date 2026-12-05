// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn the_id_is_the_one_a_fresh_counter_issues_after_the_given_number_of_ids()
-> Result<(), IdsExhausted> {
    let mut ids = SurfaceIds::default();
    let issued = [ids.next_id()?, ids.next_id()?, ids.next_id()?];
    assert_eq!(
        [
            issued_surface_id(0)?,
            issued_surface_id(1)?,
            issued_surface_id(2)?
        ],
        issued
    );
    Ok(())
}
