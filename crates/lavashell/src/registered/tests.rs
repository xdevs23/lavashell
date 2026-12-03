// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_renderer::RecordedProgram;

#[test]
fn the_store_registers_every_program_the_renderer_records()
-> Result<(), lavashell_draw::ProgramRegisteredTwice> {
    assert_eq!(RecordedProgram::unregistered_in(&registered_store())?, []);
    Ok(())
}
