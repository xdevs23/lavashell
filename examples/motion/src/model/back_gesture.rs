// SPDX-License-Identifier: GPL-3.0-only
use crate::Error;
use lavashell::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Settings,
    Display,
}

impl Page {
    fn progress(self) -> Finite {
        match self {
            Self::Display => Finite::ZERO,
            Self::Settings => Finite::ONE,
        }
    }

    fn nearest(progress: Finite) -> Self {
        if progress.get() < 0.5 {
            Self::Display
        } else {
            Self::Settings
        }
    }
}

#[derive(Clone, Copy)]
pub enum BackMotion {
    FollowsFinger { landing: MotionSpec },
    Jumps,
}

impl BackMotion {
    fn landing(self) -> MotionSpec {
        match self {
            Self::FollowsFinger { landing } => landing,
            Self::Jumps => MotionSpec::Instant,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Grab {
    x: Dp,
    progress: Finite,
}

#[derive(Clone)]
pub struct BackGesture {
    pub progress: Animation<Finite>,
    page: State<Page>,
    grab: State<Grab>,
}

impl BackGesture {
    pub(super) fn new() -> Result<Self, AnimationError> {
        Ok(Self {
            progress: Animation::new(Page::Display.progress())?,
            page: State::new(Page::Display),
            grab: State::new(Grab::default()),
        })
    }

    #[must_use]
    pub fn shows_display(&self) -> bool {
        self.page.get() == Page::Display || self.progress.is_running()
    }

    pub fn go_to(&self, page: Page, motion: BackMotion) -> Result<(), AnimationError> {
        self.land(page, motion.landing())
    }

    pub fn drag(&self, drag: DragInput, motion: BackMotion) -> Result<(), Error> {
        match drag.phase {
            DragPhase::Started => {
                let progress = self.progress.get();
                self.grab.set(Grab {
                    x: drag.position.x,
                    progress,
                });
                Ok(())
            }
            DragPhase::Moved => match motion {
                BackMotion::FollowsFinger { .. } => {
                    (self.progress.snap(self.dragged(drag)?)).map_err(Error::Motion)
                }
                BackMotion::Jumps => Ok(()),
            },
            DragPhase::Ended => {
                (self.go_to(Page::nearest(self.dragged(drag)?), motion)).map_err(Error::Motion)
            }
            DragPhase::Cancelled => self.go_to(self.page.get(), motion).map_err(Error::Motion),
        }
    }

    fn dragged(&self, drag: DragInput) -> Result<Finite, Error> {
        let grab = self.grab.get();
        let moved = (drag.position.x - grab.x) / drag.size.width;
        let share = Finite::try_new(moved).map_err(Error::Drag)?;
        Ok((grab.progress + share).clamp(Finite::ZERO, Finite::ONE))
    }

    fn land(&self, page: Page, landing: MotionSpec) -> Result<(), AnimationError> {
        self.page.set(page);
        self.progress.animate_to(page.progress(), landing)
    }

    pub(super) fn settle(&self) -> Result<(), AnimationError> {
        self.progress.snap(self.progress.target())
    }
}
