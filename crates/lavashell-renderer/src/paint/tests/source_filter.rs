// SPDX-License-Identifier: GPL-3.0-only
use super::{Screen, assert_near, leaf, premultiplied, tree};
use crate::test_error::TestError;
use crate::test_programs::{DIMMED, register_dim, register_dim_filter};
use lavashell_core::prelude::*;
use lavashell_core::scene::tree::SceneTree;

#[test]
fn a_source_filter_registered_twice_builds_no_painter() {
    let built = Screen::registered(40, 30, Affine::IDENTITY, |registered| {
        register_dim(registered);
        register_dim_filter(registered);
        Ok(())
    });
    assert!(matches!(
        built,
        Err(TestError::Renderer(crate::Error::DuplicateSourceFilter(
            DIMMED
        )))
    ));
}

fn filtered_card(filter: SourceFilterId) -> Result<SceneTree, TestError> {
    tree([leaf(1, None, crate::test_programs::filtered_card(filter))?])
}

#[test]
fn a_layer_with_a_source_filter_draws_through_the_program_registered_for_it()
-> Result<(), TestError> {
    let mut screen = Screen::registered(40, 30, Affine::IDENTITY, |registered| {
        register_dim(registered);
        Ok(())
    })?;
    screen.paint_all(&filtered_card(DIMMED)?)?;
    assert_near(screen.pixel(6, 6), premultiplied(Color::WHITE, 0.5)?);
    assert_near(screen.pixel(20, 20), premultiplied(Color::WHITE, 0.0)?);
    Ok(())
}

#[test]
fn a_layer_with_an_unregistered_source_filter_is_left_out() -> Result<(), TestError> {
    let mut screen = Screen::registered(40, 30, Affine::IDENTITY, |registered| {
        register_dim(registered);
        Ok(())
    })?;
    screen.paint_all(&filtered_card(SourceFilterId(6))?)?;
    assert_near(screen.pixel(6, 6), premultiplied(Color::WHITE, 0.0)?);
    Ok(())
}
