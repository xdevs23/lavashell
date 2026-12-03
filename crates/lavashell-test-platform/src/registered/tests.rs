// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw_fonts::{FaceStyle, FontSet, SystemFonts};
use lavashell_renderer::RecordedProgram;
use std::collections::BTreeMap;

#[test]
fn the_store_registers_every_program_the_renderer_records()
-> Result<(), lavashell_draw::ProgramRegisteredTwice> {
    assert_eq!(RecordedProgram::unregistered_in(&registered_store())?, []);
    Ok(())
}

#[test]
fn text_in_the_default_family_resolves_to_a_face_through_the_registered_provider() {
    let fonts = FontSet::new(
        BTreeMap::new(),
        SystemFonts::registered_in(&registered_store()),
    );
    let fallback = fonts.fallback(&[], FaceStyle::default());
    assert_eq!((fallback.found.len(), fallback.failures.len()), (1, 0));
}
