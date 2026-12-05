// SPDX-License-Identifier: GPL-3.0-only
use crate::testing::reject_failures;
use crate::{Error, RecordingPlatform, RenderCpuTimes};
use lavashell::prelude::App;
use lavashell_example_support::FrameLog;
use lavashell_test_platform::{
    HostScript, RecordedFrames, ScriptedHost, ScriptedSetup, registered_store,
};
use std::{cell::RefCell, rc::Rc};

pub(crate) fn record(
    app: App,
    script: HostScript,
) -> Result<(RecordedFrames, RenderCpuTimes), Error> {
    let (app, log) = FrameLog::observed(app, None);
    let gpu_timing = log.frame_timing();
    let frames = serve(script, |host| {
        reject_component_failures(app, |app| {
            on_recording_platform(app, host)?;
            Ok(log.write()?)
        })
    })?;
    let render_cpu_times = RenderCpuTimes::of(frames.frames(), gpu_timing);
    Ok((frames, render_cpu_times))
}

fn serve(
    script: HostScript,
    run: impl FnOnce(ScriptedHost) -> Result<(), Error>,
) -> Result<RecordedFrames, Error> {
    let (ran, frames) = script.serve(run);
    ran?;
    frames.map_err(Error::NotServed)
}

fn on_recording_platform(app: App, host: ScriptedHost) -> Result<(), Error> {
    lavashell_runtime::run::<RecordingPlatform>(app, registered_store(), |registered| {
        ScriptedSetup { host, registered }
    })
    .map_err(Error::Record)
}

fn reject_component_failures(
    app: App,
    run: impl FnOnce(App) -> Result<(), Error>,
) -> Result<(), Error> {
    let failures = Rc::new(RefCell::new(Vec::new()));
    let observed = Rc::clone(&failures);
    run(app.failure_observer(move |_, failure| observed.borrow_mut().push(failure)))?;
    reject_failures(failures.take())
}
