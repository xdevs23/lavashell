// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::message_chain;
use lavashell_platform::{
    FrameWorkHintSession, FrameWorkHintSessionOpen, FrameWorkHints, FrameWorkThread,
};
use std::sync::Arc;
use std::time::Duration;

enum SessionState {
    Pending,
    Active {
        session: Box<dyn FrameWorkHintSession>,
        target: Duration,
    },
    Disabled,
}

pub(crate) struct FrameWorkHintTracker {
    hints: Arc<dyn FrameWorkHints>,
    threads: Vec<FrameWorkThread>,
    state: SessionState,
}

impl FrameWorkHintTracker {
    pub(crate) fn new(hints: Arc<dyn FrameWorkHints>, mut threads: Vec<FrameWorkThread>) -> Self {
        threads.sort();
        threads.dedup();
        let state = if threads.is_empty() {
            SessionState::Disabled
        } else {
            SessionState::Pending
        };
        Self {
            hints,
            threads,
            state,
        }
    }

    pub(crate) fn set_target(&mut self, target: Duration) {
        if target.is_zero() {
            return;
        }
        match &mut self.state {
            SessionState::Pending => match self.hints.open_session(&self.threads, target) {
                Ok(FrameWorkHintSessionOpen::Opened(session)) => {
                    self.state = SessionState::Active { session, target };
                }
                Ok(FrameWorkHintSessionOpen::Unavailable(reason)) => {
                    log::debug!("frame work hints unavailable: {reason}");
                    self.state = SessionState::Disabled;
                }
                Err(error) => {
                    log::warn!(
                        "failed to open frame work hint session: {}",
                        message_chain(error)
                    );
                    self.state = SessionState::Disabled;
                }
            },
            SessionState::Active {
                session,
                target: current,
            } if *current != target => match session.update_target_work_duration(target) {
                Ok(()) => *current = target,
                Err(error) => {
                    log::warn!(
                        "failed to update frame work hint target: {}",
                        message_chain(error)
                    );
                    self.state = SessionState::Disabled;
                }
            },
            SessionState::Disabled | SessionState::Active { .. } => {}
        }
    }

    pub(crate) fn report_work(&mut self, actual: Duration) {
        if actual.is_zero() {
            return;
        }
        if let SessionState::Active { session, .. } = &mut self.state
            && let Err(error) = session.report_actual_work_duration(actual)
        {
            log::warn!(
                "failed to report frame work duration: {}",
                message_chain(error)
            );
            self.state = SessionState::Disabled;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_error::TestError;
    use lavashell_platform::{FrameWorkHintError, FrameWorkHintUnavailable};
    use std::io;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorded {
        opened: Vec<(Vec<FrameWorkThread>, Duration)>,
        targets: Vec<Duration>,
        reported: Vec<Duration>,
        closed: usize,
    }

    struct StubHints {
        recorded: Arc<Mutex<Recorded>>,
        unavailable: Option<FrameWorkHintUnavailable>,
        fail_report: bool,
    }

    struct StubSession {
        recorded: Arc<Mutex<Recorded>>,
        fail_report: bool,
    }

    impl FrameWorkHintSession for StubSession {
        fn update_target_work_duration(
            &mut self,
            target_work_duration: Duration,
        ) -> Result<(), FrameWorkHintError> {
            let Ok(mut recorded) = self.recorded.lock() else {
                return Err(FrameWorkHintError::System(io::Error::other("poisoned")));
            };
            recorded.targets.push(target_work_duration);
            Ok(())
        }

        fn report_actual_work_duration(
            &mut self,
            actual_work_duration: Duration,
        ) -> Result<(), FrameWorkHintError> {
            if self.fail_report {
                return Err(FrameWorkHintError::System(io::Error::from(
                    io::ErrorKind::BrokenPipe,
                )));
            }
            let Ok(mut recorded) = self.recorded.lock() else {
                return Err(FrameWorkHintError::System(io::Error::other("poisoned")));
            };
            recorded.reported.push(actual_work_duration);
            Ok(())
        }
    }

    impl Drop for StubSession {
        fn drop(&mut self) {
            if let Ok(mut recorded) = self.recorded.lock() {
                recorded.closed += 1;
            }
        }
    }

    impl FrameWorkHints for StubHints {
        fn current_thread(&self) -> Option<FrameWorkThread> {
            FrameWorkThread::from_raw(1)
        }

        fn open_session(
            &self,
            threads: &[FrameWorkThread],
            target_work_duration: Duration,
        ) -> Result<FrameWorkHintSessionOpen, FrameWorkHintError> {
            if let Some(reason) = self.unavailable {
                return Ok(FrameWorkHintSessionOpen::Unavailable(reason));
            }
            let Ok(mut recorded) = self.recorded.lock() else {
                return Err(FrameWorkHintError::System(io::Error::other("poisoned")));
            };
            recorded
                .opened
                .push((threads.to_vec(), target_work_duration));
            Ok(FrameWorkHintSessionOpen::Opened(Box::new(StubSession {
                recorded: Arc::clone(&self.recorded),
                fail_report: self.fail_report,
            })))
        }
    }

    fn thread(id: i32) -> Result<FrameWorkThread, TestError> {
        FrameWorkThread::from_raw(id).ok_or(TestError::Missing("positive thread id"))
    }

    #[test]
    fn tracker_opens_deduplicated_session_updates_target_and_reports_work() -> Result<(), TestError>
    {
        let recorded = Arc::new(Mutex::new(Recorded::default()));
        let hints = Arc::new(StubHints {
            recorded: Arc::clone(&recorded),
            unavailable: None,
            fail_report: false,
        });
        let (view, builder, renderer) = (thread(30)?, thread(20)?, thread(10)?);
        let mut tracker = FrameWorkHintTracker::new(hints, vec![view, builder, renderer, view]);

        let hz60 = Duration::from_nanos(16_666_667);
        let hz120 = Duration::from_nanos(8_333_333);
        tracker.set_target(hz60);
        tracker.set_target(hz60);
        tracker.report_work(Duration::from_millis(5));
        tracker.set_target(hz120);
        tracker.report_work(Duration::from_millis(3));
        drop(tracker);

        let recorded = recorded
            .lock()
            .map_err(|_poisoned| TestError::Missing("recorded lock"))?;
        assert_eq!(recorded.opened, vec![(vec![renderer, builder, view], hz60)]);
        assert_eq!(recorded.targets, vec![hz120]);
        assert_eq!(
            recorded.reported,
            vec![Duration::from_millis(5), Duration::from_millis(3)]
        );
        assert_eq!(recorded.closed, 1);
        Ok(())
    }

    #[test]
    fn tracker_disables_cleanly_when_unavailable_or_broken() -> Result<(), TestError> {
        let recorded = Arc::new(Mutex::new(Recorded::default()));
        let unavailable_hints = Arc::new(StubHints {
            recorded: Arc::clone(&recorded),
            unavailable: Some(FrameWorkHintUnavailable::UnsupportedApi),
            fail_report: false,
        });
        let mut tracker = FrameWorkHintTracker::new(unavailable_hints, vec![thread(1)?]);
        tracker.set_target(Duration::from_millis(16));
        tracker.report_work(Duration::from_millis(4));

        let failing_hints = Arc::new(StubHints {
            recorded: Arc::clone(&recorded),
            unavailable: None,
            fail_report: true,
        });
        let mut tracker = FrameWorkHintTracker::new(failing_hints, vec![thread(2)?]);
        tracker.set_target(Duration::from_millis(16));
        tracker.report_work(Duration::from_millis(4));
        tracker.set_target(Duration::from_millis(8));
        tracker.report_work(Duration::from_millis(3));

        let recorded = recorded
            .lock()
            .map_err(|_poisoned| TestError::Missing("recorded lock"))?;
        assert_eq!(recorded.opened.len(), 1);
        assert_eq!(recorded.targets, [Duration::ZERO; 0]);
        assert_eq!(recorded.reported, [Duration::ZERO; 0]);
        assert_eq!(recorded.closed, 1);
        Ok(())
    }
}
