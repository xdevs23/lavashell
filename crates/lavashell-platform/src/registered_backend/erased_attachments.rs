// SPDX-License-Identifier: GPL-3.0-only
use super::{AnyControl, QueuedMessage, RegisteredBackend};
use crate::{Reports, SurfaceAttachment, SurfaceControl};
use lavashell_actor::{Outlet, lock_ignoring_poison};
use lavashell_core::surface::SurfaceId;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::mpsc::Sender;

pub(crate) fn erase_controls_in<C: SurfaceControl>(
    Reports {
        view,
        scheduler,
        renderer,
        streams,
        clock,
    }: Reports<AnyControl, RegisteredBackend>,
) -> Reports<C, RegisteredBackend> {
    let message_senders = Mutex::new(BTreeMap::new());
    Reports {
        view,
        scheduler,
        renderer: Outlet::new(move |attachment| {
            let erased = erase_control(&mut lock_ignoring_poison(&message_senders), attachment);
            renderer.push(erased)
        }),
        streams,
        clock,
    }
}

fn erase_control<C: SurfaceControl, W>(
    message_senders: &mut BTreeMap<SurfaceId, Sender<C::Message>>,
    attachment: SurfaceAttachment<C, W>,
) -> SurfaceAttachment<AnyControl, W> {
    match attachment {
        SurfaceAttachment::Attach(attach) => {
            let surface = attach.surface;
            let attach = attach.map_control(|control| {
                let (control, sender) = AnyControl::with_messages(control);
                drop(message_senders.insert(surface, sender));
                control
            });
            SurfaceAttachment::Attach(Box::new(attach))
        }
        SurfaceAttachment::Control { surface, message } => {
            if let Some(sender) = message_senders.get(&surface) {
                let _renderer_reports_the_surface_whose_control_is_gone = sender.send(message);
            }
            SurfaceAttachment::Control {
                surface,
                message: QueuedMessage,
            }
        }
        SurfaceAttachment::Detach(surface) => {
            drop(message_senders.remove(&surface));
            SurfaceAttachment::Detach(surface)
        }
    }
}
