// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_covered_program_draws_single_source_over_with_and_without_dual_source_blending() {
    for dual_source in DualSource::ALL {
        assert_eq!(
            ProgramBrushing::Covered.route(dual_source),
            BlendRoute::SingleSource(BlendMode::SrcOver)
        );
    }
}

mod constant_layouts;
mod image_bindings;
mod instance_layout;
mod lean_varyings;
