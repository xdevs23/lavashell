// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::{HostFacts, NativeWindow};
use lavashell_actor::{Closed, SystemClock, mailbox};
use lavashell_core::surface::SurfaceId;
use lavashell_renderer::{RendererFailure, RendererImplementation, add_renderer};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle};
use std::convert::Infallible;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SendError};

#[derive(Debug, thiserror::Error)]
#[error("the stand-in renderer refuses every display")]
struct RendererRefused;

impl NamesNextStep for RendererRefused {
    fn next_step(&self) -> NextStep {
        NextStep::UpdateGraphicsDriver
    }
}

struct RefusingRenderer;

impl RendererImplementation<NativeDisplay> for RefusingRenderer {
    fn renderer_for(&self, _: NativeDisplay) -> Result<RegisteredBackend, RendererFailure> {
        Err(RendererFailure::of(RendererRefused))
    }
}

struct DisplayWithoutHandle;

impl HasDisplayHandle for DisplayWithoutHandle {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::NotSupported)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the stand-in display stops serving")]
struct ServingStopped;

impl NamesNextStep for ServingStopped {
    fn next_step(&self) -> NextStep {
        NextStep::StartInDesktopSession
    }
}

struct NumberControl;

impl SurfaceControl for NumberControl {
    type Error = Infallible;
    type Message = u32;

    fn receive(&mut self, _: u32) {}
}

const SENT_NUMBER: u32 = 3;

fn connection<P: Platform<Backend = RegisteredBackend>>(platform: P) -> Connection<P> {
    Connection {
        platform,
        backend: None,
        host: HostFacts {
            outputs: Vec::new(),
            reports_presentation: false,
        },
        clock: Arc::new(SystemClock::start()),
    }
}

struct RendererAskingDisplay;

impl Platform for RendererAskingDisplay {
    type Setup = SharedRendererImplementation<NativeDisplay>;
    type Error = RendererFailure;
    type Backend = RegisteredBackend;
    type Control = NumberControl;

    fn connect(renderer: Self::Setup) -> Result<Connection<Self>, RendererFailure> {
        let backend = renderer.renderer_for(NativeDisplay::new(DisplayWithoutHandle))?;
        Ok(Connection {
            backend: Some(backend),
            ..connection(Self)
        })
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::new()
    }

    fn serve(
        self,
        _: PlatformLinks<NumberControl, RegisteredBackend>,
    ) -> Result<(), RendererFailure> {
        Ok(())
    }
}

struct MessagingDisplay;

impl Platform for MessagingDisplay {
    type Setup = SharedRendererImplementation<NativeDisplay>;
    type Error = ServingStopped;
    type Backend = RegisteredBackend;
    type Control = NumberControl;

    fn connect(_: Self::Setup) -> Result<Connection<Self>, ServingStopped> {
        Ok(connection(Self))
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::from([Capability::Clipboard])
    }

    fn serve(
        self,
        links: PlatformLinks<NumberControl, RegisteredBackend>,
    ) -> Result<(), ServingStopped> {
        links.reports.attach(SurfaceAttachment::Control {
            surface: SurfaceId::numbered(1),
            message: SENT_NUMBER,
        });
        Err(ServingStopped)
    }
}

fn store_with_renderer() -> Store {
    let mut registered = Store::default();
    add_renderer(&mut registered, Arc::new(RefusingRenderer));
    registered
}

type ErasedAttachment = SurfaceAttachment<AnyControl, Arc<dyn NativeWindow>>;

fn links() -> (
    PlatformLinks<AnyControl, RegisteredBackend>,
    Receiver<ErasedAttachment>,
) {
    let (attached, attachments) = mpsc::channel();
    let (_requests, requests) = mailbox();
    let links = PlatformLinks {
        reports: Reports {
            view: Outlet::new(|_| Ok(())),
            scheduler: Outlet::new(|_| Ok(())),
            renderer: Outlet::new(move |attachment| {
                attached
                    .send(attachment)
                    .map_err(|SendError(_unreceived)| Closed)
            }),
            streams: Outlet::new(|_| Ok(())),
            clock: Arc::new(SystemClock::start()),
        },
        requests,
    };
    (links, attachments)
}

#[test]
fn a_store_without_a_display_fails_to_connect() {
    assert!(matches!(
        RegisteredDisplay::connect(store_with_renderer()),
        Err(RegisteredDisplayError::NoDisplayRegistered)
    ));
}

#[test]
fn the_display_fails_to_connect_without_a_renderer_for_native_displays() {
    let mut registered = Store::default();
    add_display::<MessagingDisplay>(&mut registered);

    assert!(matches!(
        RegisteredDisplay::connect(registered),
        Err(RegisteredDisplayError::NoRendererRegistered)
    ));
}

#[test]
fn the_display_connects_with_the_renderer_that_the_store_contains() {
    let mut registered = store_with_renderer();
    add_display::<RendererAskingDisplay>(&mut registered);

    let refusal = RegisteredDisplay::connect(registered).err();

    assert!(matches!(refusal, Some(RegisteredDisplayError::Connect(_))));
    assert_eq!(
        refusal.as_ref().map(ToString::to_string).as_deref(),
        Some("the stand-in renderer refuses every display")
    );
    assert_eq!(
        refusal.as_ref().map(NamesNextStep::next_step),
        Some(NextStep::UpdateGraphicsDriver)
    );
}

#[test]
fn the_display_serves_its_capabilities_messages_and_error() -> Result<(), RegisteredDisplayError> {
    let mut registered = store_with_renderer();
    add_display::<MessagingDisplay>(&mut registered);
    let Connection { platform, .. } = RegisteredDisplay::connect(registered)?;
    let (links, attachments) = links();

    let capabilities = Platform::capabilities(&platform);
    let served = platform.serve(links).err();

    assert_eq!(capabilities, BTreeSet::from([Capability::Clipboard]));
    assert!(matches!(served, Some(RegisteredDisplayError::Serve(_))));
    assert_eq!(
        served.as_ref().map(NamesNextStep::next_step),
        Some(NextStep::StartInDesktopSession)
    );
    let message = match attachments.recv() {
        Ok(SurfaceAttachment::Control { message, .. }) => message.downcast::<u32>().ok(),
        _ => None,
    };
    assert_eq!(message.as_deref(), Some(&SENT_NUMBER));
    Ok(())
}
