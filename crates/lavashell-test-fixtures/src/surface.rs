// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::surface::{SurfaceId, SurfaceIds};
use lavashell_ids::IdsExhausted;

pub fn issued_surface_id(issued_before: u64) -> Result<SurfaceId, IdsExhausted> {
    let mut ids = SurfaceIds::default();
    let mut issued = ids.next_id()?;
    for _ in 0..issued_before {
        issued = ids.next_id()?;
    }
    Ok(issued)
}

#[cfg(test)]
mod tests;
