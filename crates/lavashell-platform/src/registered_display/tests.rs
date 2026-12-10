// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_links::{connection_without_outputs, links_forwarding_attachments};
use crate::{NativeDisplay, SurfaceAttachment, SurfaceControl};
use lavashell_ids::IdsExhausted;
use lavashell_renderer::{RendererFailure, RendererImplementation, add_renderer, select_renderer};
use lavashell_store::{ContenderRank, ProbeOutcome, Selected, SelectionError};
use lavashell_test_fixtures::issued_surface_id;
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle};
use std::convert::Infallible;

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
    fn renderer_for(
        &self,
        _: &NativeDisplay,
        _: &Arc<Store>,
    ) -> ProbeOutcome<RegisteredBackend, RendererFailure> {
        ProbeOutcome::Failed(RendererFailure::of(NoRendererForDisplay))
    }
}

struct DisplayWithoutHandle;

impl HasDisplayHandle for DisplayWithoutHandle {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::NotSupported)
    }
}

#[derive(Debug, thiserror::Error)]
enum ServingStopped {
    #[error("the stand-in display stops serving")]
    Stopped,
    #[error("the stand-in display has no surface to detach")]
    NoSurface(#[from] IdsExhausted),
}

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

struct RendererAskingDisplay;

impl Platform for RendererAskingDisplay {
    type Setup = Arc<Store>;
    type Error = SelectionError<RendererFailure>;
    type Backend = RegisteredBackend;
    type Control = NumberControl;

    fn connect(registered: Arc<Store>) -> Result<Connection<Self>, Self::Error> {
        let display = NativeDisplay::new(DisplayWithoutHandle);
        let Selected { value: backend, .. } = select_renderer(&display, &registered)?;
        Ok(Connection {
            backend: Some(backend),
            ..connection_without_outputs(Self)
        })
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::new()
    }

    fn frame_work_hints(&self) -> Option<Arc<dyn FrameWorkHints>> {
        None
    }

    fn serve(self, _: PlatformLinks<NumberControl, RegisteredBackend>) -> Result<(), Self::Error> {
        Ok(())
    }
}

struct ReportingDisplay;

impl Platform for ReportingDisplay {
    type Setup = Arc<Store>;
    type Error = ServingStopped;
    type Backend = RegisteredBackend;
    type Control = NumberControl;

    fn connect(_: Self::Setup) -> Result<Connection<Self>, ServingStopped> {
        Ok(connection_without_outputs(Self))
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::from([Capability::Clipboard])
    }

    fn frame_work_hints(&self) -> Option<Arc<dyn FrameWorkHints>> {
        None
    }

    fn serve(
        self,
        links: PlatformLinks<NumberControl, RegisteredBackend>,
    ) -> Result<(), ServingStopped> {
        links
            .reports
            .attach(SurfaceAttachment::Detach(issued_surface_id(1)?));
        Err(ServingStopped::Stopped)
    }
}

fn store_with_renderer() -> Store {
    let mut registered = Store::default();
    add_renderer(
        &mut registered,
        "failing",
        ContenderRank::Standard,
        Arc::new(FailingRenderer),
    );
    registered
}

#[test]
fn a_store_without_a_display_fails_to_connect() {
    assert!(matches!(
        RegisteredDisplay::connect(store_with_renderer()),
        Err(RegisteredDisplayError::NoDisplayRegistered)
    ));
}

#[test]
fn a_display_selecting_from_a_store_without_renderers_fails_to_connect() {
    let mut registered = Store::default();
    add_display::<RendererAskingDisplay>(&mut registered);

    let failure = RegisteredDisplay::connect(registered).err();

    assert_eq!(
        failure.as_ref().map(ToString::to_string).as_deref(),
        Some("every registered display fails to connect: nothing registered is ready")
    );
    assert_eq!(
        failure.as_ref().map(NamesNextStep::next_step),
        Some(NextStep::UseSupportingPlatform)
    );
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
            "every registered display fails to connect: nothing registered is ready: failing \
             fails: the stand-in renderer fails for every display"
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
            "every registered display fails to connect: nothing registered is ready: failing \
             fails: the stand-in renderer fails for every display; after that, nothing \
             registered is ready: failing fails: the stand-in renderer fails for every display"
        )
    );
}

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error("the registered display failed")]
    RegisteredDisplay(#[from] RegisteredDisplayError),
    #[error("no more surface ids could be issued")]
    SurfaceIds(#[from] IdsExhausted),
}

#[test]
fn the_registered_display_returns_the_capabilities_reports_and_error_of_the_display()
-> Result<(), TestError> {
    let mut registered = store_with_renderer();
    add_display::<ReportingDisplay>(&mut registered);
    let Connection { platform, .. } = RegisteredDisplay::connect(registered)?;
    let (links, attachments) = links_forwarding_attachments();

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
        Ok(SurfaceAttachment::Detach(detached)) if detached == issued_surface_id(1)?
    ));
    Ok(())
}
