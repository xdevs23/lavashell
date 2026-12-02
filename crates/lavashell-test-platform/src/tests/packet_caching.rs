// SPDX-License-Identifier: GPL-3.0-only
use super::{BLUE, SIXTY_HERTZ, TestError, TestResult, app};
use crate::{HostBackend, HostScript, ScriptedSetup, TestPlatform};
use lavashell_core::prelude::{Color, Density, DpExt, Easing, Modifier, Tween};
use lavashell_renderer::PacketCaching;
use lavashell_runtime::run;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

fn leaves_placed_from_the_cache(caching: PacketCaching) -> Result<u64, TestError> {
    let tween = Tween::new(Duration::from_millis(100))
        .easing(Easing::Linear)
        .preserve_velocity(false);
    let cache_hits = Rc::new(Cell::new(0));
    let counted = Rc::clone(&cache_hits);
    let app = app(move |ui| {
        ui.spacer(40.dp(), 40.dp(), Modifier::new().background(Color::WHITE));
        ui.scoped("moving", Modifier::new().opacity(0.5), move |ui| {
            match ui.animate_presence("width", 100.dp(), 0.dp(), tween) {
                Ok(width) => ui.spacer(width.get(), 20.dp(), Modifier::new().background(BLUE)),
                Err(error) => ui.fail(error),
            }
        });
    })?
    .packet_caching(caching)
    .frame_observer(move |report| {
        if let Some(submission) = report.submission {
            counted.set(submission.render.cache_hits);
        }
    });
    let script = HostScript::new(Density::ONE).record_until_rest(SIXTY_HERTZ);
    let (ran, frames) = script.serve(|host| {
        run::<TestPlatform<HostBackend>>(app, crate::registered_store(), |registered| {
            ScriptedSetup { host, registered }
        })
    });
    ran?;
    let _frames_recorded_by_the_script = frames?;
    Ok(cache_hits.get())
}

#[test]
fn a_run_without_packet_caching_places_no_leaf_from_the_cache_while_a_sibling_moves() -> TestResult
{
    assert_ne!(leaves_placed_from_the_cache(PacketCaching::Enabled)?, 0);
    assert_eq!(leaves_placed_from_the_cache(PacketCaching::Disabled)?, 0);
    Ok(())
}
