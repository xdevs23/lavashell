// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::{NativeWindow, SurfaceAttachment, SurfaceControl};
use lavashell_actor::{Closed, Outlet};
use lavashell_core::surface::SurfaceId;
use lavashell_renderer::{RendererFailure, RendererImplementation, add_renderer};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle};
use std::convert::Infallible;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SendError};

#[derive(Debug, thiserror::Error)]
#[error("the stand-in renderer fails for every display")]
struct NoRendererForDisplay;

impl NamesNextStep for NoRendererForDisplay {
    fn next_step(&self) -> NextStep {
        NextStep::UpdateGraphicsDriver
    }
}

struct FailingRenderer;

impl RendererImplementation<NativeDisplay> for FailingRenderer {
    fn renderer_for(&self, _: NativeDisplay) -> Result<RegisteredBackend, RendererFailure> {
        Err(RendererFailure::of(NoRendererForDisplay))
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

const DETACHED_SURFACE: SurfaceId = SurfaceId::numbered(1);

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
            ..Connection::without_outputs(Self)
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

struct ReportingDisplay;

impl Platform for ReportingDisplay {
    type Setup = SharedRendererImplementation<NativeDisplay>;
    type Error = ServingStopped;
    type Backend = RegisteredBackend;
    type Control = NumberControl;

    fn connect(_: Self::Setup) -> Result<Connection<Self>, ServingStopped> {
        Ok(Connection::without_outputs(Self))
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::from([Capability::Clipboard])
    }

    fn serve(
        self,
        links: PlatformLinks<NumberControl, RegisteredBackend>,
    ) -> Result<(), ServingStopped> {
        links
            .reports
            .attach(SurfaceAttachment::Detach(DETACHED_SURFACE));
        Err(ServingStopped)
    }
}

fn store_with_renderer() -> Store {
    let mut registered = Store::default();
    add_renderer(&mut registered, Arc::new(FailingRenderer));
    registered
}

type ErasedAttachment = SurfaceAttachment<AnyControl, Arc<dyn NativeWindow>>;

fn links() -> (
    PlatformLinks<AnyControl, RegisteredBackend>,
    Receiver<ErasedAttachment>,
) {
    let (attached, attachments) = mpsc::channel();
    let mut links = PlatformLinks::discarding_reports();
    links.reports.renderer = Outlet::new(move |attachment| {
        (attached.send(attachment)).map_err(|SendError(_unreceived)| Closed)
    });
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
    add_display::<ReportingDisplay>(&mut registered);

    assert!(matches!(
        RegisteredDisplay::connect(registered),
        Err(RegisteredDisplayError::NoRendererRegistered)
    ));
}

#[test]
fn the_display_connects_with_the_renderer_that_the_store_contains() {
    let mut registered = store_with_renderer();
    add_display::<RendererAskingDisplay>(&mut registered);

    let failure = RegisteredDisplay::connect(registered).err();

    assert!(matches!(failure, Some(RegisteredDisplayError::Connect(_))));
    assert_eq!(
        failure.as_ref().map(ToString::to_string).as_deref(),
        Some(
            "every registered display fails to connect: the stand-in renderer fails for every display"
        )
    );
    assert_eq!(
        failure.as_ref().map(NamesNextStep::next_step),
        Some(NextStep::UpdateGraphicsDriver)
    );
}

#[test]
fn a_display_that_fails_to_connect_leaves_the_next_registered_display_to_connect()
-> Result<(), RegisteredDisplayError> {
    let mut registered = store_with_renderer();
    add_display::<RendererAskingDisplay>(&mut registered);
    add_display::<ReportingDisplay>(&mut registered);

    let Connection { platform, .. } = RegisteredDisplay::connect(registered)?;

    assert_eq!(
        Platform::capabilities(&platform),
        BTreeSet::from([Capability::Clipboard])
    );
    Ok(())
}

#[test]
fn the_error_names_the_failure_of_every_registered_display_in_order() {
    let mut registered = store_with_renderer();
    add_display::<RendererAskingDisplay>(&mut registered);
    add_display::<RendererAskingDisplay>(&mut registered);

    let failure = RegisteredDisplay::connect(registered).err();

    assert_eq!(
        failure.as_ref().map(ToString::to_string).as_deref(),
        Some(
            "every registered display fails to connect: the stand-in renderer fails for every \
             display; after that, the stand-in renderer fails for every display"
        )
    );
}

#[test]
fn the_registered_display_returns_the_capabilities_reports_and_error_of_the_display()
-> Result<(), RegisteredDisplayError> {
    let mut registered = store_with_renderer();
    add_display::<ReportingDisplay>(&mut registered);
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
    assert!(matches!(
        attachments.recv(),
        Ok(SurfaceAttachment::Detach(DETACHED_SURFACE))
    ));
    Ok(())
}
