// SPDX-License-Identifier: GPL-3.0-only
use crate::Error;
use lavashell_actor::lock_ignoring_poison;
use std::sync::{Arc, Mutex, mpsc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WakeProgress {
    More,
    Ended,
}

struct WakesState {
    receiver: mpsc::Receiver<WakeProgress>,
    ended: bool,
}

#[derive(Clone)]
pub struct AppWakeSender(mpsc::Sender<WakeProgress>);

#[derive(Clone)]
pub struct AppWakes(Arc<Mutex<WakesState>>);

#[must_use]
pub fn app_wakes() -> (AppWakeSender, AppWakes) {
    let (sender, receiver) = mpsc::channel();
    (
        AppWakeSender(sender),
        AppWakes(Arc::new(Mutex::new(WakesState {
            receiver,
            ended: false,
        }))),
    )
}

impl AppWakeSender {
    pub fn wake(&self) {
        match self.0.send(WakeProgress::More) {
            Ok(()) | Err(mpsc::SendError(_)) => {}
        }
    }

    pub fn end(&self) {
        match self.0.send(WakeProgress::Ended) {
            Ok(()) | Err(mpsc::SendError(_)) => {}
        }
    }
}

impl AppWakes {
    pub(crate) fn wait(&self) -> Result<WakeProgress, Error> {
        let mut state = lock_ignoring_poison(&self.0);
        if state.ended {
            return Ok(WakeProgress::Ended);
        }
        let progress = state.receiver.recv().map_err(Error::AppWakesGone)?;
        if progress == WakeProgress::Ended {
            state.ended = true;
        }
        Ok(progress)
    }
}
