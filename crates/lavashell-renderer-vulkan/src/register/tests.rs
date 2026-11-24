// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use lavashell_renderer::{Fonts, Offscreen, registered_renderers};

#[test]
fn the_registered_renderer_starts_offscreen_and_hands_out_a_painter() -> Result<(), TestError> {
    let mut store = Store::default();
    register(&mut store);

    let started = (registered_renderers::<Offscreen>(&store))
        .map(|renderer| renderer.start(Offscreen))
        .collect::<Result<Vec<_>, _>>()?;
    let painters = (started.iter())
        .map(|renderer| renderer.painter(&Fonts::new()))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(painters.len(), 1);
    Ok(())
}
