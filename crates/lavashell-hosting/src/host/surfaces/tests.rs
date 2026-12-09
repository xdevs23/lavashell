// SPDX-License-Identifier: GPL-3.0-only
use super::{HostedSurfaces, SurfaceArrival, SurfaceEventOutcome};
use crate::host::GuestDetached;
use crate::host::connection::OutgoingHostMessage;
use lavashell_actor::Closed;
use lavashell_core::image::StreamId;
use lavashell_draw::ExternalAlpha;
use lavashell_hosting_protocol::{
    ColorEncoding, FixedRate, FormatModifier as WireModifier, FrameSequence, GuestDevice,
    HostMessage, NonZeroDuration, Present, PresentTiming, Primaries, RecolorSurface, RefreshConfig,
    RefreshTarget, RgbFormat, SupportedFormat, SupportedFormats, SurfaceAccess, SurfaceAlpha,
    SurfaceAnswer, SurfaceColor, SurfaceFormat, SurfaceId, SurfaceOutcome, SurfacePixels,
    SurfaceRefusal, SurfaceRequest, SurfaceSize, Transfer, YcbcrEncoding, YcbcrFormat, YcbcrModel,
    YcbcrRange,
};
use lavashell_platform::{
    ExportedAccess, ExportedBacking, ExportedDmaBuf, ExportedPlane, ExportedSurface,
    ExportedSurfaceCommand, ExportedSurfaceEvent, ExportedSurfaceQueue, ExportedSurfaceQueueClosed,
    ExportedSurfaceRefusal, ExportedSurfaceSpec, ExportedSurfaces,
    FormatModifier as PlatformModifier,
};
use std::io;
use std::num::{NonZeroU8, NonZeroU32};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Detached(#[from] GuestDetached),
    #[error(transparent)]
    QueueClosed(#[from] ExportedSurfaceQueueClosed),
    #[error(transparent)]
    Closed(#[from] Closed),
    #[error(transparent)]
    DuplicateFormat(#[from] lavashell_hosting_protocol::FormatListedTwice),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("test helper received zero for a non-zero field")]
    ZeroValue,
    #[error("missing expected command or message")]
    Missing,
}

struct CompletedCreate {
    stream: StreamId,
    events: lavashell_actor::Outlet<ExportedSurfaceEvent>,
    spec: ExportedSurfaceSpec,
    outgoing: OutgoingHostMessage,
}

fn non_zero_u32(value: u32) -> Result<NonZeroU32, TestError> {
    NonZeroU32::new(value).ok_or(TestError::ZeroValue)
}

fn non_zero_u8(value: u8) -> Result<NonZeroU8, TestError> {
    NonZeroU8::new(value).ok_or(TestError::ZeroValue)
}

fn rgba8_request(
    surface: SurfaceId,
    access: SurfaceAccess,
    buffers: u8,
) -> Result<SurfaceRequest, TestError> {
    Ok(SurfaceRequest {
        surface,
        size: SurfaceSize {
            width: non_zero_u32(16)?,
            height: non_zero_u32(16)?,
        },
        pixels: SurfacePixels::Rgb {
            format: RgbFormat::Rgba8,
            alpha: SurfaceAlpha::Premultiplied,
        },
        primaries: Primaries::Srgb,
        transfer: Transfer::Srgb,
        access,
        buffers: non_zero_u8(buffers)?,
        refresh: RefreshConfig::Variable,
    })
}

fn dummy_fd() -> Result<OwnedFd, io::Error> {
    let (left, right) = UnixStream::pair()?;
    drop(right);
    Ok(OwnedFd::from(left))
}

fn dummy_dma_bufs(count: usize) -> Result<Vec<ExportedDmaBuf>, TestError> {
    let mut buffers = Vec::with_capacity(count);
    for _ in 0..count {
        buffers.push(ExportedDmaBuf {
            fd: dummy_fd()?,
            planes: vec![ExportedPlane {
                offset: 0,
                row_stride: non_zero_u32(64)?,
            }],
        });
    }
    Ok(buffers)
}

fn complete_create(
    surfaces: &mut HostedSurfaces,
    queue: &ExportedSurfaceQueue,
    buffer_count: usize,
) -> Result<CompletedCreate, TestError> {
    let mut commands = queue.take_arrived()?;
    let ExportedSurfaceCommand::Create {
        spec,
        events,
        reply,
    } = commands.pop().ok_or(TestError::Missing)?
    else {
        return Err(TestError::Missing);
    };
    let stream = StreamId::default();
    reply.push(Ok(ExportedSurface {
        stream: stream.clone(),
        backing: ExportedBacking::DmaBuf {
            modifier: PlatformModifier::LINEAR,
            buffers: dummy_dma_bufs(buffer_count)?,
        },
    }))?;
    let mut arrived = surfaces.take_arrived()?;
    let SurfaceArrival::Created {
        surface,
        create_id,
        created,
    } = arrived.pop().ok_or(TestError::Missing)?
    else {
        return Err(TestError::Missing);
    };
    let outgoing = surfaces
        .finish_create(surface, create_id, created)
        .ok_or(TestError::Missing)?;
    Ok(CompletedCreate {
        stream,
        events,
        spec,
        outgoing,
    })
}

fn restrictive_guest_device() -> Result<GuestDevice, TestError> {
    Ok(GuestDevice {
        render_node: Some(0xe280),
        formats: SupportedFormats::try_new([SupportedFormat {
            format: SurfaceFormat::Rgb(RgbFormat::Rgb10A2),
            modifiers: vec![WireModifier(0x0100_0000_0000_0001)],
        }])?,
    })
}

#[test]
fn a_new_present_between_frame_into_and_presented_never_overwrites_the_framed_presentation_report()
-> Result<(), TestError> {
    let (exporter, queue) = ExportedSurfaces::channel();
    let mut surfaces = HostedSurfaces::new(exporter);
    let surface = SurfaceId(1);
    assert!(
        surfaces
            .request(rgba8_request(surface, SurfaceAccess::Cpu, 2)?)?
            .is_none()
    );
    let created = complete_create(&mut surfaces, &queue, 2)?;
    assert!(matches!(
        created.outgoing,
        OutgoingHostMessage::HandedBuffers { .. }
    ));

    let first = surfaces.present(
        Present {
            surface,
            buffer: 0,
            ready: None,
            timing: PresentTiming::Due(FrameSequence(10)),
        },
        Duration::ZERO,
    )?;
    assert!(first.shown.is_some());
    surfaces.mark_framed(|id| id == surface);

    let second = surfaces.present(
        Present {
            surface,
            buffer: 1,
            ready: None,
            timing: PresentTiming::Due(FrameSequence(11)),
        },
        Duration::from_millis(16),
    )?;
    assert!(second.shown.is_some());

    let presented = surfaces.presented_messages(Duration::from_millis(16), None);
    assert_eq!(presented.len(), 1);
    let HostMessage::Presented(first_report) = &presented[0] else {
        return Err(TestError::Missing);
    };
    assert_eq!(first_report.target, RefreshTarget::Surface(surface));
    assert_eq!(first_report.sequence, Some(FrameSequence(10)));

    surfaces.mark_framed(|id| id == surface);
    let presented_next = surfaces.presented_messages(Duration::from_millis(32), None);
    assert_eq!(presented_next.len(), 1);
    let HostMessage::Presented(second_report) = &presented_next[0] else {
        return Err(TestError::Missing);
    };
    assert_eq!(second_report.sequence, Some(FrameSequence(11)));
    Ok(())
}

#[test]
fn two_due_presents_committed_before_one_mark_framed_both_report_presented() -> Result<(), TestError>
{
    let (exporter, queue) = ExportedSurfaces::channel();
    let mut surfaces = HostedSurfaces::new(exporter);
    let surface = SurfaceId(1);
    assert!(
        surfaces
            .request(rgba8_request(surface, SurfaceAccess::Cpu, 2)?)?
            .is_none()
    );
    let created = complete_create(&mut surfaces, &queue, 2)?;
    assert!(matches!(
        created.outgoing,
        OutgoingHostMessage::HandedBuffers { .. }
    ));

    let first = surfaces.present(
        Present {
            surface,
            buffer: 0,
            ready: None,
            timing: PresentTiming::Due(FrameSequence(20)),
        },
        Duration::ZERO,
    )?;
    assert!(first.shown.is_some());

    let second = surfaces.present(
        Present {
            surface,
            buffer: 1,
            ready: None,
            timing: PresentTiming::Due(FrameSequence(21)),
        },
        Duration::from_millis(4),
    )?;
    assert!(second.shown.is_some());

    surfaces.mark_framed(|id| id == surface);
    let presented = surfaces.presented_messages(Duration::from_millis(16), None);
    let sequences: Vec<Option<FrameSequence>> = presented
        .into_iter()
        .map(|message| match message {
            HostMessage::Presented(report) => {
                assert_eq!(report.target, RefreshTarget::Surface(surface));
                Ok(report.sequence)
            }
            _ => Err(TestError::Missing),
        })
        .collect::<Result<_, _>>()?;
    assert_eq!(
        sequences,
        vec![Some(FrameSequence(20)), Some(FrameSequence(21))]
    );
    Ok(())
}

#[test]
fn gpu_surface_before_guest_device_uses_linear() -> Result<(), TestError> {
    let (exporter, queue) = ExportedSurfaces::channel();
    let mut surfaces = HostedSurfaces::new(exporter);

    assert!(
        surfaces
            .request(rgba8_request(SurfaceId(1), SurfaceAccess::Gpu, 1)?)?
            .is_none()
    );
    let mut commands = queue.take_arrived()?;
    let ExportedSurfaceCommand::Create { spec, .. } = commands.pop().ok_or(TestError::Missing)?
    else {
        return Err(TestError::Missing);
    };
    assert_eq!(spec.access, ExportedAccess::Gpu);
    assert_eq!(spec.allowed_modifiers, Some(vec![PlatformModifier::LINEAR]));
    assert_eq!(spec.guest_render_node, None);
    Ok(())
}

#[test]
fn cpu_surface_ignores_restrictive_guest_device() -> Result<(), TestError> {
    let (exporter, queue) = ExportedSurfaces::channel();
    let mut surfaces = HostedSurfaces::new(exporter);
    surfaces.set_device(restrictive_guest_device()?);

    assert!(
        surfaces
            .request(rgba8_request(SurfaceId(2), SurfaceAccess::Cpu, 1)?)?
            .is_none()
    );
    let mut cpu_commands = queue.take_arrived()?;
    let ExportedSurfaceCommand::Create { spec: cpu_spec, .. } =
        cpu_commands.pop().ok_or(TestError::Missing)?
    else {
        return Err(TestError::Missing);
    };
    assert_eq!(cpu_spec.access, ExportedAccess::Cpu);
    assert_eq!(
        cpu_spec.allowed_modifiers,
        Some(vec![PlatformModifier::LINEAR])
    );
    assert_eq!(cpu_spec.guest_render_node, None);
    Ok(())
}

#[test]
fn gpu_surface_is_refused_when_guest_device_excludes_format() -> Result<(), TestError> {
    let (exporter, queue) = ExportedSurfaces::channel();
    let mut surfaces = HostedSurfaces::new(exporter);
    surfaces.set_device(restrictive_guest_device()?);

    let gpu_refused = surfaces
        .request(rgba8_request(SurfaceId(3), SurfaceAccess::Gpu, 1)?)?
        .ok_or(TestError::Missing)?;
    assert!(matches!(
        gpu_refused,
        OutgoingHostMessage::Plain(HostMessage::Surface(SurfaceAnswer {
            surface: SurfaceId(3),
            outcome: SurfaceOutcome::Refused(SurfaceRefusal::UnsupportedFormat),
        }))
    ));
    drop(queue);
    Ok(())
}

#[test]
fn pending_surfaces_accept_set_refresh_and_recolor_and_apply_them_on_completion()
-> Result<(), TestError> {
    let (exporter, queue) = ExportedSurfaces::channel();
    let mut surfaces = HostedSurfaces::new(exporter);
    let surface = SurfaceId(5);
    assert!(
        surfaces
            .request(rgba8_request(surface, SurfaceAccess::Cpu, 1)?)?
            .is_none()
    );

    let interval = NonZeroDuration::new(Duration::from_millis(20)).ok_or(TestError::Missing)?;
    surfaces.set_refresh(surface, RefreshConfig::Fixed(FixedRate::Interval(interval)))?;
    let updated_recolor = surfaces.recolor(RecolorSurface {
        surface,
        color: SurfaceColor {
            primaries: Primaries::DisplayP3,
            transfer: Transfer::Linear,
            encoding: ColorEncoding::Rgb(SurfaceAlpha::Straight),
        },
    })?;
    assert!(updated_recolor.is_none());

    let created = complete_create(&mut surfaces, &queue, 1)?;
    assert!(matches!(
        created.outgoing,
        OutgoingHostMessage::HandedBuffers { .. }
    ));

    let outcome = surfaces.present(
        Present {
            surface,
            buffer: 0,
            ready: None,
            timing: PresentTiming::Now,
        },
        Duration::ZERO,
    )?;
    assert!(outcome.shown.is_some());

    let mut commands = queue.take_arrived()?;
    let ExportedSurfaceCommand::Present { color, .. } = commands.pop().ok_or(TestError::Missing)?
    else {
        return Err(TestError::Missing);
    };
    assert_eq!(color.alpha, ExternalAlpha::Straight);
    assert!(surfaces.needs_frame(Duration::ZERO));
    Ok(())
}

#[test]
fn surface_loss_emits_host_message_and_ignores_stale_messages() -> Result<(), TestError> {
    let (exporter, queue) = ExportedSurfaces::channel();
    let mut surfaces = HostedSurfaces::new(exporter);
    let surface = SurfaceId(9);
    assert!(
        surfaces
            .request(rgba8_request(surface, SurfaceAccess::Cpu, 1)?)?
            .is_none()
    );
    let created = complete_create(&mut surfaces, &queue, 1)?;

    created.events.push(ExportedSurfaceEvent::Lost {
        stream: created.stream,
    })?;
    let mut arrived = surfaces.take_arrived()?;
    let SurfaceArrival::Event(event) = arrived.pop().ok_or(TestError::Missing)? else {
        return Err(TestError::Missing);
    };
    let outcome = surfaces.handle_event(event);
    assert!(matches!(
        outcome,
        SurfaceEventOutcome::Lost {
            surface: SurfaceId(9),
            outgoing: OutgoingHostMessage::Plain(HostMessage::SurfaceLost(SurfaceId(9))),
        }
    ));

    let stale_present = surfaces.present(
        Present {
            surface,
            buffer: 0,
            ready: None,
            timing: PresentTiming::Now,
        },
        Duration::ZERO,
    )?;
    assert!(stale_present.shown.is_none());
    assert!(
        surfaces
            .recolor(RecolorSurface {
                surface,
                color: SurfaceColor {
                    primaries: Primaries::Srgb,
                    transfer: Transfer::Srgb,
                    encoding: ColorEncoding::Rgb(SurfaceAlpha::Opaque),
                },
            })?
            .is_none()
    );
    surfaces.set_refresh(surface, RefreshConfig::Variable)?;
    assert!(surfaces.contains(surface));
    Ok(())
}

#[test]
fn lost_surface_id_can_be_recreated() -> Result<(), TestError> {
    let (exporter, queue) = ExportedSurfaces::channel();
    let mut surfaces = HostedSurfaces::new(exporter);
    let surface = SurfaceId(9);
    assert!(
        surfaces
            .request(rgba8_request(surface, SurfaceAccess::Cpu, 1)?)?
            .is_none()
    );
    let created = complete_create(&mut surfaces, &queue, 1)?;

    created.events.push(ExportedSurfaceEvent::Lost {
        stream: created.stream,
    })?;
    let mut arrived = surfaces.take_arrived()?;
    let SurfaceArrival::Event(event) = arrived.pop().ok_or(TestError::Missing)? else {
        return Err(TestError::Missing);
    };
    let outcome = surfaces.handle_event(event);
    assert!(matches!(outcome, SurfaceEventOutcome::Lost { .. }));

    assert!(
        surfaces
            .request(rgba8_request(surface, SurfaceAccess::Cpu, 1)?)?
            .is_none()
    );
    let recreated = complete_create(&mut surfaces, &queue, 1)?;
    assert!(matches!(
        recreated.outgoing,
        OutgoingHostMessage::HandedBuffers { .. }
    ));
    Ok(())
}

#[test]
fn refused_surfaces_ignore_pipelined_messages_until_destroyed_or_recreated() -> Result<(), TestError>
{
    let (exporter, queue) = ExportedSurfaces::channel();
    let mut surfaces = HostedSurfaces::new(exporter);
    let surface = SurfaceId(14);
    assert!(
        surfaces
            .request(rgba8_request(surface, SurfaceAccess::Cpu, 1)?)?
            .is_none()
    );
    let mut commands = queue.take_arrived()?;
    let ExportedSurfaceCommand::Create { reply, .. } = commands.pop().ok_or(TestError::Missing)?
    else {
        return Err(TestError::Missing);
    };
    reply.push(Err(ExportedSurfaceRefusal::OutOfDeviceMemory))?;
    let mut arrived = surfaces.take_arrived()?;
    let SurfaceArrival::Created {
        surface: created_surface,
        create_id,
        created,
    } = arrived.pop().ok_or(TestError::Missing)?
    else {
        return Err(TestError::Missing);
    };
    let refusal = surfaces
        .finish_create(created_surface, create_id, created)
        .ok_or(TestError::Missing)?;
    assert!(matches!(
        refusal,
        OutgoingHostMessage::Plain(HostMessage::Surface(SurfaceAnswer {
            surface: SurfaceId(14),
            outcome: SurfaceOutcome::Refused(SurfaceRefusal::OutOfDeviceMemory),
        }))
    ));

    assert!(
        surfaces
            .recolor(RecolorSurface {
                surface,
                color: SurfaceColor {
                    primaries: Primaries::Srgb,
                    transfer: Transfer::Srgb,
                    encoding: ColorEncoding::Rgb(SurfaceAlpha::Opaque),
                },
            })?
            .is_none()
    );
    surfaces.set_refresh(surface, RefreshConfig::Variable)?;
    surfaces.destroy(surface)?;
    assert!(matches!(
        surfaces.destroy(surface),
        Err(GuestDetached::UnknownSurface(SurfaceId(14)))
    ));

    assert!(
        surfaces
            .request(rgba8_request(surface, SurfaceAccess::Cpu, 1)?)?
            .is_none()
    );
    let recreated = complete_create(&mut surfaces, &queue, 1)?;
    assert!(matches!(
        recreated.outgoing,
        OutgoingHostMessage::HandedBuffers { .. }
    ));
    Ok(())
}

#[test]
fn ycbcr_surface_request_is_refused_as_unsupported_format() -> Result<(), TestError> {
    let (exporter, queue) = ExportedSurfaces::channel();
    let mut surfaces = HostedSurfaces::new(exporter);
    let ycbcr_request = SurfaceRequest {
        surface: SurfaceId(1),
        size: SurfaceSize {
            width: non_zero_u32(16)?,
            height: non_zero_u32(16)?,
        },
        pixels: SurfacePixels::Ycbcr {
            format: YcbcrFormat::Nv12,
            encoding: YcbcrEncoding {
                model: YcbcrModel::Bt709,
                range: YcbcrRange::Narrow,
            },
        },
        primaries: Primaries::Srgb,
        transfer: Transfer::Srgb,
        access: SurfaceAccess::Cpu,
        buffers: non_zero_u8(1)?,
        refresh: RefreshConfig::Variable,
    };
    let ycbcr_reply = surfaces.request(ycbcr_request)?.ok_or(TestError::Missing)?;
    assert!(matches!(
        ycbcr_reply,
        OutgoingHostMessage::Plain(HostMessage::Surface(SurfaceAnswer {
            surface: SurfaceId(1),
            outcome: SurfaceOutcome::Refused(SurfaceRefusal::UnsupportedFormat),
        }))
    ));
    surfaces.set_refresh(SurfaceId(1), RefreshConfig::Variable)?;
    drop(queue);
    Ok(())
}

#[test]
fn mismatched_buffer_count_destroys_stream_and_refuses_as_unavailable() -> Result<(), TestError> {
    let (exporter, queue) = ExportedSurfaces::channel();
    let mut surfaces = HostedSurfaces::new(exporter);
    assert!(
        surfaces
            .request(rgba8_request(SurfaceId(2), SurfaceAccess::Cpu, 2)?)?
            .is_none()
    );
    let completed = complete_create(&mut surfaces, &queue, 1)?;
    assert!(matches!(
        completed.outgoing,
        OutgoingHostMessage::Plain(HostMessage::Surface(SurfaceAnswer {
            surface: SurfaceId(2),
            outcome: SurfaceOutcome::Refused(SurfaceRefusal::Unavailable),
        }))
    ));
    let mut cleanup = queue.take_arrived()?;
    assert!(matches!(
        cleanup.pop(),
        Some(ExportedSurfaceCommand::Destroy { .. })
    ));
    Ok(())
}

#[test]
fn recoloring_rgb_surface_with_ycbcr_detaches_with_incompatible_color() -> Result<(), TestError> {
    let (exporter, queue) = ExportedSurfaces::channel();
    let mut surfaces = HostedSurfaces::new(exporter);
    assert!(
        surfaces
            .request(rgba8_request(SurfaceId(3), SurfaceAccess::Cpu, 1)?)?
            .is_none()
    );
    let created = complete_create(&mut surfaces, &queue, 1)?;
    assert_eq!(created.spec.buffers.get(), 1);
    assert!(matches!(
        created.outgoing,
        OutgoingHostMessage::HandedBuffers { .. }
    ));
    drop((created.stream, created.events));
    let bad_recolor = surfaces.recolor(RecolorSurface {
        surface: SurfaceId(3),
        color: SurfaceColor {
            primaries: Primaries::Srgb,
            transfer: Transfer::Srgb,
            encoding: ColorEncoding::Ycbcr(YcbcrEncoding {
                model: YcbcrModel::Bt709,
                range: YcbcrRange::Narrow,
            }),
        },
    });
    assert!(matches!(
        bad_recolor,
        Err(GuestDetached::IncompatibleColor(SurfaceId(3)))
    ));
    Ok(())
}

#[test]
fn closed_exporter_queue_refuses_surface_request_as_unavailable() -> Result<(), TestError> {
    let (exporter, queue) = ExportedSurfaces::channel();
    let mut surfaces = HostedSurfaces::new(exporter);
    queue.close();
    let closed_reply = surfaces
        .request(rgba8_request(SurfaceId(4), SurfaceAccess::Cpu, 1)?)?
        .ok_or(TestError::Missing)?;
    assert!(matches!(
        closed_reply,
        OutgoingHostMessage::Plain(HostMessage::Surface(SurfaceAnswer {
            surface: SurfaceId(4),
            outcome: SurfaceOutcome::Refused(SurfaceRefusal::Unavailable),
        }))
    ));
    assert_eq!(
        super::conversion::map_refusal(ExportedSurfaceRefusal::Unavailable),
        SurfaceRefusal::Unavailable
    );
    Ok(())
}
