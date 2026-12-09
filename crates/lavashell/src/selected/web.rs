// SPDX-License-Identifier: GPL-3.0-only
use crate::RunError;
use crate::registered::registered_store;
use lavashell_actor::TimedEventLoop;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_runtime::{App, PreparedRun};
use lavashell_web::{WebSetup, prepare_display};
use std::rc::Rc;

pub use lavashell_web::{
    BrowserEventLoop, JsException, WebCanvas, WebExtensions, WebPage, WebPlatformError,
    install_console_logger, install_panic_hook,
};

pub type Platform = lavashell_web::WebPlatform;

pub async fn run(app: App, page: WebPage) -> Result<(), RunError> {
    run_with_extensions(app, page, WebExtensions::standard()).await
}

pub async fn run_with_extensions(
    app: App,
    page: WebPage,
    extensions: WebExtensions,
) -> Result<(), RunError> {
    let event_loop: Rc<dyn TimedEventLoop> = Rc::new(
        BrowserEventLoop::new()
            .map_err(|error| RunError(lavashell_runtime::RunError::Platform(error)))?,
    );
    let prepared = PreparedRun::of::<Platform>(app, registered_store()).map_err(RunError)?;
    let offered = prepare_display(&page, prepared.registered()).await;
    let (done_tx, done_rx) = async_channel::bounded(1);
    prepared.run_on_event_loop::<Platform>(
        |registered| WebSetup {
            page,
            registered,
            offered,
            extensions,
        },
        &event_loop,
        move |result| {
            drop(done_tx.try_send(result.map_err(RunError)));
        },
    );
    match done_rx.recv().await {
        Ok(result) => result,
        Err(async_channel::RecvError) => Err(RunError(lavashell_runtime::RunError::Platform(
            WebPlatformError::EventLoopDropped,
        ))),
    }
}

impl NamesNextStep for RunError {
    fn next_step(&self) -> NextStep {
        self.0.next_step()
    }
}
