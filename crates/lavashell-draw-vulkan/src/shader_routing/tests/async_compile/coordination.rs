// SPDX-License-Identifier: GPL-3.0-only
use super::super::super::*;
use super::super::{drawn, smaller_groups_much_faster, without_a_stored_calibration};
use super::{drive_until_compiled, rect_scene, shape_key};
use crate::pipelines::{PipelineKey, Pipelines, TargetFormat};
use crate::shader_calibration::{CalibrationKey, ProbeReply, ProbeRequest, StoredCalibration};
use crate::test_device::{DeviceTestFailure, open_test_device};
use lavashell_actor::{Closed, Receiver, Sender, mailbox};
use lavashell_draw::{BlendMode, PixelExtent, ProgramLayer};
use lavashell_draw_gpu::DrawnShading;
use lavashell_draw_shaders::{BlendRoute, Brushing, MenuGroup, MenuGroups};
use lavashell_enum_values::FlagSet;
use lavashell_vulkan::{MeasuredShaderCalibration, PipelineCache, ShaderProbes};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

struct ControlledProbe {
    link: ProbeLink,
    requests_rx: Receiver<ProbeRequest>,
    replies_tx: Sender<ProbeReply>,
}

fn controlled_probe(cache: &Arc<PipelineCache>) -> Result<ControlledProbe, DeviceTestFailure> {
    let copied = cache.copied()?;
    let (requests_tx, requests_rx) = mailbox();
    let (replies_tx, replies_rx) = mailbox();
    let link = ProbeLink {
        cancelled: Arc::new(AtomicBool::new(false)),
        built_pipelines: copied,
        requests: Some(requests_tx),
        replies: replies_rx,
        handle: None,
    };
    Ok(ControlledProbe {
        link,
        requests_rx,
        replies_tx,
    })
}

fn take_probe_requests(
    requests_rx: &Receiver<ProbeRequest>,
) -> Result<Vec<ProbeRequest>, DeviceTestFailure> {
    requests_rx
        .take_arrived()
        .map_err(|Closed| DeviceTestFailure::Missing("open probe request mailbox"))
}

#[test]
fn probing_ticks_wait_until_in_flight_compiles_complete() -> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut backend = without_a_stored_calibration(&device, ShaderProbes::Allowed)?;
    let cache = Arc::clone(backend.resources.pipelines.cache());
    let ControlledProbe {
        link: probe_link,
        requests_rx: probe_rx,
        replies_tx: probe_replies,
    } = controlled_probe(&cache)?;
    let calibration = (backend.resources.routing.calibration.as_mut())
        .ok_or(DeviceTestFailure::Missing("calibrating shader routing"))?;
    calibration.state = CalibrationState::Probing(probe_link);

    let rect_plan = rect_scene()?;
    let rects_key = shape_key(MenuGroup::Rects.group(), TargetFormat::Rgba16F);
    drawn(&mut backend, &rect_plan)?;
    assert!(
        backend
            .resources
            .routing
            .compiler
            .as_ref()
            .is_some_and(|compiler| compiler.is_in_flight(rects_key))
    );
    assert!(take_probe_requests(&probe_rx)?.is_empty());

    drive_until_compiled(&mut backend, &[rects_key], |backend| {
        drawn(backend, &rect_plan)
    })?;
    assert!(
        backend
            .resources
            .routing
            .compiler
            .as_ref()
            .is_some_and(|compiler| !compiler.has_in_flight())
    );

    let resumed = take_probe_requests(&probe_rx)?;
    assert!(matches!(resumed.as_slice(), [ProbeRequest::Tick]));
    drop(probe_replies);
    Ok(())
}

#[test]
fn prebuilt_adoption_keeps_compiler_in_flight_until_compiler_reply_arrives()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let cache = PipelineCache::new(&device, None)?;
    let mut pipelines = Pipelines::new(&cache, &ProgramLayer::default())?;
    let key = CalibrationKey::of(&device.physical_device().properties());
    let costs = smaller_groups_much_faster()?;
    let record = StoredCalibration::encode(&costs, MenuGroups::new(MenuGroup::ALL), &key)?;
    let store = CalibrationStore::new(key, MeasuredShaderCalibration::default());
    let mut routing = ShaderRouting::calibrating(store, Some(&record), ShaderProbes::Allowed);

    let ControlledProbe {
        link: probe_link,
        requests_rx: probe_rx,
        replies_tx: probe_replies,
    } = controlled_probe(&cache)?;
    let rects_key = shape_key(MenuGroup::Rects.group(), TargetFormat::Rgba16F);

    let mut prebuild_pipelines = pipelines.sharing_shapes(&cache);
    prebuild_pipelines.prepare([rects_key])?;
    let prebuilt = prebuild_pipelines.built([rects_key]);
    let Ok(()) = probe_replies.push(ProbeReply::Prebuilt {
        partition: Arc::new(Partition::specialized()),
        pipelines: prebuilt,
    }) else {
        return Err(DeviceTestFailure::Missing("open probe reply mailbox"));
    };

    let calibration = (routing.calibration.as_mut())
        .ok_or(DeviceTestFailure::Missing("calibrating shader routing"))?;
    calibration.state = CalibrationState::Calibrated {
        link: Some(probe_link),
        costs,
        pending_prebuild: Some(HashSet::from([rects_key])),
    };

    let mut compiler = AsyncCompiler::new();
    compiler = compiler
        .request(&pipelines, vec![rects_key])
        .ok_or(DeviceTestFailure::Missing("async pipeline compiler"))?;
    routing.compiler = Some(compiler);
    assert!(
        routing
            .compiler
            .as_ref()
            .is_some_and(|active| active.is_in_flight(rects_key))
    );

    routing.calibration = (routing.calibration.take())
        .and_then(|calibration| calibration.take_replies(&mut pipelines, &mut routing.partition));
    assert!(pipelines.is_built(rects_key));
    assert!(
        routing
            .compiler
            .as_ref()
            .is_some_and(|active| active.is_in_flight(rects_key))
    );
    assert!(take_probe_requests(&probe_rx)?.is_empty());
    Ok(())
}

#[test]
fn prebuild_and_request_compile_exclude_each_others_pending_keys() -> Result<(), DeviceTestFailure>
{
    let device = open_test_device()?;
    let cache = PipelineCache::new(&device, None)?;
    let pipelines = Pipelines::new(&cache, &ProgramLayer::default())?;
    let key = CalibrationKey::of(&device.physical_device().properties());
    let costs = smaller_groups_much_faster()?;
    let record = StoredCalibration::encode(&costs, MenuGroups::new(MenuGroup::ALL), &key)?;
    let store = CalibrationStore::new(key, MeasuredShaderCalibration::default());
    let mut routing = ShaderRouting::calibrating(store, Some(&record), ShaderProbes::Allowed);
    routing.route_by(Arc::new(Partition::full()));

    let ControlledProbe {
        link: probe_link,
        requests_rx: probe_rx,
        replies_tx: probe_replies,
    } = controlled_probe(&cache)?;
    let calibration = (routing.calibration.as_mut())
        .ok_or(DeviceTestFailure::Missing("calibrating shader routing"))?;
    calibration.state = CalibrationState::Calibrated {
        link: Some(probe_link),
        costs,
        pending_prebuild: None,
    };
    calibration.frames_since_evaluation = FRAMES_BETWEEN_EVALUATIONS - 1;

    let rects_key = shape_key(MenuGroup::Rects.group(), TargetFormat::Rgba16F);
    routing.request_compile(&pipelines, vec![rects_key]);
    assert!(
        routing
            .compiler
            .as_ref()
            .is_some_and(|compiler| compiler.is_in_flight(rects_key))
    );

    let range = PixelExtent::new(64, 64)?.pixel_range();
    let rects_piece = DrawnShading {
        brushing: Brushing::Shape,
        route: BlendRoute::SingleSource(BlendMode::SrcOver),
        needs: MenuGroup::Rects.group().features(),
    };
    let curves_piece = DrawnShading {
        brushing: Brushing::Shape,
        route: BlendRoute::SingleSource(BlendMode::SrcOver),
        needs: MenuGroup::Curves.group().features(),
    };
    if let Some(workload) = routing.pieces(TargetFormat::Rgba16F).workload {
        workload.count_drawn(rects_piece, Some(&range));
        workload.count_drawn(curves_piece, Some(&range));
    }

    routing.frame_submitted(&pipelines, true);
    let arrived = take_probe_requests(&probe_rx)?;
    let Some(ProbeRequest::Prebuild { partition, keys }) = arrived.into_iter().next() else {
        return Err(DeviceTestFailure::Missing("a prebuild probe request"));
    };
    let expected_curves = PipelineKey::Draw(
        curves_piece.brushing,
        curves_piece.route,
        partition.group_of(curves_piece.needs),
        TargetFormat::Rgba16F,
    );
    assert!(!keys.contains(&rects_key));
    assert_eq!(keys, vec![expected_curves]);

    let shadows_key = shape_key(MenuGroup::PureShadows.group(), TargetFormat::Rgba16F);
    routing.request_compile(&pipelines, vec![expected_curves, shadows_key]);
    assert!(routing.compiler.as_ref().is_some_and(|compiler| {
        !compiler.is_in_flight(expected_curves) && compiler.is_in_flight(shadows_key)
    }));
    drop(probe_replies);
    Ok(())
}

#[test]
fn probe_worker_failure_keeps_async_compiler_running() -> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let cache = PipelineCache::new(&device, None)?;
    let mut pipelines = Pipelines::new(&cache, &ProgramLayer::default())?;
    let key = CalibrationKey::of(&device.physical_device().properties());
    let store = CalibrationStore::new(key, MeasuredShaderCalibration::default());
    let mut routing = ShaderRouting::calibrating(store, None, ShaderProbes::Allowed);
    let ControlledProbe {
        link: probe_link,
        requests_rx: probe_rx,
        replies_tx: probe_replies,
    } = controlled_probe(&cache)?;
    let calibration = (routing.calibration.as_mut())
        .ok_or(DeviceTestFailure::Missing("calibrating shader routing"))?;
    calibration.state = CalibrationState::Probing(probe_link);

    drop(probe_replies);
    routing.start_frame(&mut pipelines);
    assert!(routing.calibration.is_none());
    assert!(routing.compiles_asynchronously());
    assert!(probe_rx.take_arrived().is_err());
    Ok(())
}
