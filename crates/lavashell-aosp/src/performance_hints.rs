// SPDX-License-Identifier: GPL-3.0-only
use crate::dynamic_symbols::lookup_function;
use lavashell_platform::{
    FrameWorkHintError, FrameWorkHintSession, FrameWorkHintSessionOpen, FrameWorkHintUnavailable,
    FrameWorkHints, FrameWorkThread,
};
use ndk_sys::{APerformanceHintManager, APerformanceHintSession};
use std::ffi::c_int;
use std::io;
use std::ptr::NonNull;
use std::sync::OnceLock;
use std::time::Duration;

type GetManager = unsafe extern "C" fn() -> *mut APerformanceHintManager;
type CreateSession = unsafe extern "C" fn(
    *mut APerformanceHintManager,
    *const i32,
    usize,
    i64,
) -> *mut APerformanceHintSession;
type UpdateTargetWorkDuration = unsafe extern "C" fn(*mut APerformanceHintSession, i64) -> c_int;
type ReportActualWorkDuration = unsafe extern "C" fn(*mut APerformanceHintSession, i64) -> c_int;
type CloseSession = unsafe extern "C" fn(*mut APerformanceHintSession);

#[derive(Clone, Copy)]
struct PerformanceHintApi {
    get_manager: GetManager,
    create_session: CreateSession,
    update_target_work_duration: UpdateTargetWorkDuration,
    report_actual_work_duration: ReportActualWorkDuration,
    close_session: CloseSession,
}

impl PerformanceHintApi {
    fn load() -> Option<Self> {
        // SAFETY: `APerformanceHint_getManager` is an NDK API 33 C function matching `GetManager`.
        let get_manager = unsafe { lookup_function(c"APerformanceHint_getManager") }?;
        // SAFETY: `APerformanceHint_createSession` is an NDK API 33 C function matching `CreateSession`.
        let create_session = unsafe { lookup_function(c"APerformanceHint_createSession") }?;
        // SAFETY: `APerformanceHint_updateTargetWorkDuration` is an NDK API 33 C function matching
        // `UpdateTargetWorkDuration`.
        let update_target_work_duration =
            unsafe { lookup_function(c"APerformanceHint_updateTargetWorkDuration") }?;
        // SAFETY: `APerformanceHint_reportActualWorkDuration` is an NDK API 33 C function matching
        // `ReportActualWorkDuration`.
        let report_actual_work_duration =
            unsafe { lookup_function(c"APerformanceHint_reportActualWorkDuration") }?;
        // SAFETY: `APerformanceHint_closeSession` is an NDK API 33 C function matching `CloseSession`.
        let close_session = unsafe { lookup_function(c"APerformanceHint_closeSession") }?;
        Some(Self {
            get_manager,
            create_session,
            update_target_work_duration,
            report_actual_work_duration,
            close_session,
        })
    }
}

#[derive(Default)]
pub(crate) struct AospFrameWorkHints {
    api: OnceLock<Option<PerformanceHintApi>>,
}

impl FrameWorkHints for AospFrameWorkHints {
    fn current_thread(&self) -> Option<FrameWorkThread> {
        FrameWorkThread::from_raw(rustix::thread::gettid().as_raw_nonzero().get())
    }

    fn open_session(
        &self,
        threads: &[FrameWorkThread],
        target_work_duration: Duration,
    ) -> Result<FrameWorkHintSessionOpen, FrameWorkHintError> {
        if threads.is_empty() {
            return Err(FrameWorkHintError::EmptyThreads);
        }
        let target_nanos = positive_nanos(target_work_duration)?;
        let Some(api) = *self.api.get_or_init(PerformanceHintApi::load) else {
            return Ok(FrameWorkHintSessionOpen::Unavailable(
                FrameWorkHintUnavailable::UnsupportedApi,
            ));
        };
        // SAFETY: `APerformanceHint_getManager` takes no arguments and returns a process-global handle
        // or null when unavailable; the workspace has no safe wrapper for API 33+ performance hints.
        let Some(manager) = NonNull::new(unsafe { (api.get_manager)() }) else {
            return Ok(FrameWorkHintSessionOpen::Unavailable(
                FrameWorkHintUnavailable::ServiceUnavailable,
            ));
        };
        let tids: Vec<i32> = threads.iter().map(|thread| thread.raw()).collect();
        // SAFETY: `manager` is a live `APerformanceHintManager` returned above, `tids` is a non-empty valid slice
        // of thread IDs for the duration of the call, and `target_nanos` is strictly positive.
        let session = NonNull::new(unsafe {
            (api.create_session)(manager.as_ptr(), tids.as_ptr(), tids.len(), target_nanos)
        });
        let Some(session) = session else {
            return Ok(FrameWorkHintSessionOpen::Unavailable(
                FrameWorkHintUnavailable::SessionRejected,
            ));
        };
        Ok(FrameWorkHintSessionOpen::Opened(Box::new(
            AospPerformanceHintSession { api, session },
        )))
    }
}

struct AospPerformanceHintSession {
    api: PerformanceHintApi,
    session: NonNull<APerformanceHintSession>,
}

// SAFETY: `AospPerformanceHintSession` exclusively owns its `APerformanceHintSession` handle, never shares it
// across threads simultaneously (`&mut self` for all updates and `Drop` for closing), and NDK allows using and
// closing a session from any single owning thread.
unsafe impl Send for AospPerformanceHintSession {}

impl FrameWorkHintSession for AospPerformanceHintSession {
    fn update_target_work_duration(
        &mut self,
        target_work_duration: Duration,
    ) -> Result<(), FrameWorkHintError> {
        let target_nanos = positive_nanos(target_work_duration)?;
        // SAFETY: `self.session` is a live `APerformanceHintSession` owned exclusively by `self`, and
        // `target_nanos` is strictly positive.
        let status =
            unsafe { (self.api.update_target_work_duration)(self.session.as_ptr(), target_nanos) };
        check_status(status)
    }

    fn report_actual_work_duration(
        &mut self,
        actual_work_duration: Duration,
    ) -> Result<(), FrameWorkHintError> {
        let actual_nanos = positive_nanos(actual_work_duration)?;
        // SAFETY: `self.session` is a live `APerformanceHintSession` owned exclusively by `self`, and
        // `actual_nanos` is strictly positive.
        let status =
            unsafe { (self.api.report_actual_work_duration)(self.session.as_ptr(), actual_nanos) };
        check_status(status)
    }
}

impl Drop for AospPerformanceHintSession {
    fn drop(&mut self) {
        // SAFETY: `self.session` was returned by `APerformanceHint_createSession` and is closed exactly once
        // here when its sole owner is dropped.
        unsafe { (self.api.close_session)(self.session.as_ptr()) };
    }
}

fn positive_nanos(duration: Duration) -> Result<i64, FrameWorkHintError> {
    i64::try_from(duration.as_nanos())
        .ok()
        .filter(|nanos| *nanos > 0)
        .ok_or(FrameWorkHintError::InvalidDuration)
}

fn check_status(status: c_int) -> Result<(), FrameWorkHintError> {
    if status == 0 {
        Ok(())
    } else {
        Err(FrameWorkHintError::System(io::Error::from_raw_os_error(
            status,
        )))
    }
}
