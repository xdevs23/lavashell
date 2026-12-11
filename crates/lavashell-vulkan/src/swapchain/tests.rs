// SPDX-License-Identifier: GPL-3.0-only
use super::{Fit, PresentOutcome, Presented, classify_present};
use crate::Error;
use ash::vk;

#[test]
fn queued_present_results_retain_their_present_fence() {
    assert!(matches!(
        classify_present(Ok(false)),
        PresentOutcome::Queued(Ok(Presented::Shown(Fit::Optimal)))
    ));
    assert!(matches!(
        classify_present(Ok(true)),
        PresentOutcome::Queued(Ok(Presented::Shown(Fit::Suboptimal)))
    ));
    assert!(matches!(
        classify_present(Err(vk::Result::ERROR_OUT_OF_DATE_KHR)),
        PresentOutcome::Queued(Ok(Presented::OutOfDate))
    ));
    for error in [
        vk::Result::ERROR_SURFACE_LOST_KHR,
        vk::Result::ERROR_FULL_SCREEN_EXCLUSIVE_MODE_LOST_EXT,
    ] {
        assert!(
            matches!(
                classify_present(Err(error)),
                PresentOutcome::Queued(Err(Error::Present(code))) if code == error
            ),
            "{error:?}"
        );
    }
}

#[test]
fn non_queued_present_errors_release_their_present_fence() {
    for error in [
        vk::Result::ERROR_DEVICE_LOST,
        vk::Result::ERROR_OUT_OF_HOST_MEMORY,
        vk::Result::ERROR_OUT_OF_DEVICE_MEMORY,
    ] {
        assert!(
            matches!(
                classify_present(Err(error)),
                PresentOutcome::NotQueued(Error::Present(code)) if code == error
            ),
            "{error:?}"
        );
    }
}
