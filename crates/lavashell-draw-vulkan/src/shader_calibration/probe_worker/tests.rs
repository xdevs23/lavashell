// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::VulkanDrawError;
use crate::test_device::{DeviceTestFailure, open_test_device};
use lavashell_actor::{Receiver, mailbox};
use lavashell_draw::{BlendMode, ProgramLayer};
use lavashell_draw_shaders::{BlendRoute, Brushing, ShaderGroup};
use lavashell_vulkan::PipelineCache;

#[derive(Debug, thiserror::Error)]
enum CalibrationTestFailure {
    #[error(transparent)]
    Device(#[from] DeviceTestFailure),
    #[error(transparent)]
    Backend(#[from] VulkanDrawError),
    #[error(transparent)]
    Vulkan(#[from] lavashell_vulkan::Error),
    #[error(transparent)]
    Probe(#[from] ProbeFailure),
    #[error("the worker started without a probe session")]
    NoSession,
    #[error("the warm-up ended before the probing measured anything")]
    WarmUpEnded,
}

fn started_worker(
    cancelled: bool,
) -> Result<(ProbeWorker, Receiver<ProbeReply>), CalibrationTestFailure> {
    let device = open_test_device()?;
    let cache = PipelineCache::new(&device, None)?;
    let renderer = VulkanDrawBackend::new(&cache, &ProgramLayer::default())?;
    let probing = VulkanDrawBackend::probing(renderer.resources.pipelines.sharing_shapes(&cache))?;
    let (replies_to, replies) = mailbox();
    let cancelled = Arc::new(AtomicBool::new(cancelled));
    Ok((ProbeWorker::start(probing, replies_to, cancelled)?, replies))
}

fn no_reply_arrived(replies: &Receiver<ProbeReply>) -> bool {
    (replies.take_arrived()).is_ok_and(|arrived| arrived.is_empty())
}

#[test]
fn every_frame_of_the_warm_up_draws_on_a_device_and_reports_the_time_it_took()
-> Result<(), CalibrationTestFailure> {
    let (mut worker, replies) = started_worker(false)?;
    let ProbeWorker {
        backend, session, ..
    } = &mut worker;
    let session = session.as_mut().ok_or(CalibrationTestFailure::NoSession)?;
    while session.probing.size() == ProbeSize::WARMING {
        let frame = (session.probing.next_frame()).ok_or(CalibrationTestFailure::WarmUpEnded)?;
        let time = session.draw(backend, frame)?;
        assert!(time > Duration::ZERO);
        let frame_time_inside_any_budget = Duration::from_nanos(1);
        let building_time_is_not_the_subject = Duration::ZERO;
        let warming = (session.probing).record(
            frame_time_inside_any_budget,
            building_time_is_not_the_subject,
        )?;
        assert!(warming.is_none());
    }
    assert!(no_reply_arrived(&replies));
    Ok(())
}

#[test]
fn a_cancelled_worker_stops_before_it_draws_a_probe_frame() -> Result<(), CalibrationTestFailure> {
    let (mut worker, replies) = started_worker(true)?;
    assert_eq!(worker.handle(ProbeRequest::Tick)?, Flow::Stop);
    let session = worker.session.ok_or(CalibrationTestFailure::NoSession)?;
    assert!(session.plans.is_empty());
    assert!(no_reply_arrived(&replies));
    Ok(())
}

#[test]
fn a_cancelled_worker_stops_before_it_builds_a_pipeline_of_a_prebuild()
-> Result<(), CalibrationTestFailure> {
    let (mut worker, replies) = started_worker(true)?;
    let key = PipelineKey::Draw(
        Brushing::Shape,
        BlendRoute::SingleSource(BlendMode::SrcOver),
        ShaderGroup::full(),
        crate::pipelines::TargetFormat::Rgba16F,
    );
    let prebuild = ProbeRequest::Prebuild {
        partition: Arc::new(Partition::full()),
        keys: vec![key],
    };
    assert_eq!(worker.handle(prebuild)?, Flow::Stop);
    assert!(!worker.backend.pipelines().is_built(key));
    assert!(no_reply_arrived(&replies));
    Ok(())
}
