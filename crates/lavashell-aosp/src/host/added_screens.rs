// SPDX-License-Identifier: GPL-3.0-only
use crate::output::HostDisplay;
use lavashell_actor::lock_ignoring_poison;
use lavashell_core::id_counter::{IdCounter, IdsExhausted};
use lavashell_platform::OutputId;
use std::mem;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub(crate) struct AddedScreens {
    main: OutputId,
    waiting: Arc<Mutex<Waiting>>,
}

struct Waiting {
    ids: IdCounter,
    screens: Vec<(OutputId, HostDisplay)>,
}

impl AddedScreens {
    pub(crate) fn new(main: HostDisplay) -> Self {
        let (first, ids) = IdCounter::issue_first();
        let main_output = OutputId(first);
        let waiting = Waiting {
            ids,
            screens: vec![(main_output, main)],
        };
        Self {
            main: main_output,
            waiting: Arc::new(Mutex::new(waiting)),
        }
    }

    pub(crate) fn main(&self) -> OutputId {
        self.main
    }

    pub(crate) fn add(&self, display: HostDisplay) -> Result<OutputId, IdsExhausted> {
        let mut waiting = lock_ignoring_poison(&self.waiting);
        let output = OutputId(waiting.ids.next_id()?);
        waiting.screens.push((output, display));
        Ok(output)
    }

    pub(crate) fn take(&self) -> Vec<(OutputId, HostDisplay)> {
        mem::take(&mut lock_ignoring_poison(&self.waiting).screens)
    }
}
