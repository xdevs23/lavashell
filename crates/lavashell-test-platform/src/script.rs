// SPDX-License-Identifier: GPL-3.0-only
use crate::platform::ScriptedHost;
use crate::{AppWakes, Error, FrameInterval, PacedLinks, RecordedFrames};
use lavashell_core::units::Density;
use lavashell_draw::WorkingImage;
use lavashell_platform::{KeyboardDevice, PlatformEvent};
use std::io;
use std::sync::mpsc;
use std::time::Duration;

pub(crate) type ShownCheck = Box<dyn Fn(&WorkingImage) -> bool + Send>;
pub(crate) type AccessibilityCheck = Box<dyn Fn(&accesskit::TreeUpdate) -> bool + Send>;
pub(crate) type AccessibilityActionBuilder =
    Box<dyn FnOnce(&accesskit::TreeUpdate) -> Option<accesskit::ActionRequest> + Send>;

pub struct HostScript {
    pub(crate) density: Density,
    pub(crate) steps: Vec<Step>,
}

pub(crate) enum Step {
    Report(PlatformEvent),
    FocusKeyboard {
        keyboard: KeyboardDevice,
        app_id: String,
    },
    ActivateAccessibility {
        app_id: String,
    },
    DeactivateAccessibility {
        app_id: String,
    },
    WaitForAccessibility {
        app_id: String,
        wakes: AppWakes,
        check: AccessibilityCheck,
    },
    AccessibilityAction {
        app_id: String,
        build: AccessibilityActionBuilder,
    },
    PlayUntil(Duration),
    RecordUntilRest(FrameInterval),
    RecordPaced(PacedLinks),
    RecordUntilShown {
        app_id: String,
        wakes: AppWakes,
        every: FrameInterval,
        shown: ShownCheck,
    },
    Perform(Box<dyn FnOnce() -> io::Result<()> + Send>),
    ExpectRunEnd,
}

impl HostScript {
    #[must_use]
    pub fn new(density: Density) -> Self {
        Self {
            density,
            steps: Vec::new(),
        }
    }

    #[must_use]
    pub fn report(mut self, event: impl Into<PlatformEvent>) -> Self {
        self.steps.push(Step::Report(event.into()));
        self
    }

    #[must_use]
    pub fn focus_keyboard(mut self, keyboard: KeyboardDevice, app_id: impl Into<String>) -> Self {
        self.steps.push(Step::FocusKeyboard {
            keyboard,
            app_id: app_id.into(),
        });
        self
    }

    #[must_use]
    pub fn activate_accessibility(mut self, app_id: impl Into<String>) -> Self {
        self.steps.push(Step::ActivateAccessibility {
            app_id: app_id.into(),
        });
        self
    }

    #[must_use]
    pub fn deactivate_accessibility(mut self, app_id: impl Into<String>) -> Self {
        self.steps.push(Step::DeactivateAccessibility {
            app_id: app_id.into(),
        });
        self
    }

    #[must_use]
    pub fn wait_for_accessibility(
        mut self,
        app_id: impl Into<String>,
        wakes: &AppWakes,
        check: impl Fn(&accesskit::TreeUpdate) -> bool + Send + 'static,
    ) -> Self {
        self.steps.push(Step::WaitForAccessibility {
            app_id: app_id.into(),
            wakes: wakes.clone(),
            check: Box::new(check),
        });
        self
    }

    #[must_use]
    pub fn accessibility_action(
        mut self,
        app_id: impl Into<String>,
        build: impl FnOnce(&accesskit::TreeUpdate) -> Option<accesskit::ActionRequest> + Send + 'static,
    ) -> Self {
        self.steps.push(Step::AccessibilityAction {
            app_id: app_id.into(),
            build: Box::new(build),
        });
        self
    }

    #[must_use]
    pub fn play_until(mut self, time: Duration) -> Self {
        self.steps.push(Step::PlayUntil(time));
        self
    }

    #[must_use]
    pub fn record_until_rest(mut self, every: FrameInterval) -> Self {
        self.steps.push(Step::RecordUntilRest(every));
        self
    }

    #[must_use]
    pub fn record_paced(mut self, links: PacedLinks) -> Self {
        self.steps.push(Step::RecordPaced(links));
        self
    }

    #[must_use]
    pub fn record_until_shown(
        mut self,
        app_id: impl Into<String>,
        wakes: &AppWakes,
        every: FrameInterval,
        shown: impl Fn(&WorkingImage) -> bool + Send + 'static,
    ) -> Self {
        self.steps.push(Step::RecordUntilShown {
            app_id: app_id.into(),
            wakes: wakes.clone(),
            every,
            shown: Box::new(shown),
        });
        self
    }

    #[must_use]
    pub fn perform(mut self, action: impl FnOnce() -> io::Result<()> + Send + 'static) -> Self {
        self.steps.push(Step::Perform(Box::new(action)));
        self
    }

    #[must_use]
    pub fn expect_run_end(mut self) -> Self {
        self.steps.push(Step::ExpectRunEnd);
        self
    }

    pub fn serve<T>(
        self,
        run: impl FnOnce(ScriptedHost) -> T,
    ) -> (T, Result<RecordedFrames, Error>) {
        let (recorded, frames) = mpsc::channel();
        let ran = run(ScriptedHost {
            script: self,
            recorded,
        });
        (ran, frames.recv().map_err(Error::NotServed))
    }
}

impl Step {
    pub(crate) fn records(&self) -> bool {
        matches!(
            self,
            Self::RecordUntilRest(_) | Self::RecordPaced(_) | Self::RecordUntilShown { .. }
        )
    }
}
