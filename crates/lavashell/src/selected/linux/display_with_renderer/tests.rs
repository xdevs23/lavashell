// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::selected::stand_in_display::{DisplayFailed, NoControl, StandInDisplay, links};
use lavashell_platform::RegisteredBackend;
use lavashell_renderer::{RendererFailure, RendererImplementation, add_renderer};
use lavashell_renderer_vulkan::HeadlessBackend;
use std::sync::Arc;

struct RendererStandIn;

impl RendererImplementation<NativeDisplay> for RendererStandIn {
    fn renderer_for(&self, _: NativeDisplay) -> Result<RegisteredBackend, RendererFailure> {
        Err(RendererFailure::of(DisplayFailed))
    }
}

fn renderer_stand_in() -> SharedRendererImplementation<NativeDisplay> {
    Arc::new(RendererStandIn)
}

struct DisplayFailingToConnect;

impl Platform for DisplayFailingToConnect {
    type Setup = SharedRendererImplementation<NativeDisplay>;
    type Error = DisplayFailed;
    type Backend = HeadlessBackend;
    type Control = NoControl;

    fn connect(_renderer: Self::Setup) -> Result<Connection<Self>, DisplayFailed> {
        Err(DisplayFailed)
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::new()
    }

    fn serve(self, _links: PlatformLinks<NoControl, HeadlessBackend>) -> Result<(), DisplayFailed> {
        Ok(())
    }
}

type ConnectingDisplay = StandInDisplay<SharedRendererImplementation<NativeDisplay>>;

fn store_with(renderer: SharedRendererImplementation<NativeDisplay>) -> Store {
    let mut registered = Store::default();
    add_renderer(&mut registered, renderer);
    registered
}

#[test]
fn the_display_fails_to_connect_without_a_renderer_for_native_displays() {
    assert!(matches!(
        DisplayWithRenderer::<ConnectingDisplay>::connect(Store::default()),
        Err(DisplayWithRendererError::NoRendererRegistered)
    ));
}

#[test]
fn the_display_uses_the_renderer_that_the_store_contains()
-> Result<(), DisplayWithRendererError<DisplayFailed>> {
    let renderer = renderer_stand_in();

    let Connection { platform, .. } =
        DisplayWithRenderer::<ConnectingDisplay>::connect(store_with(Arc::clone(&renderer)))?;

    assert!(Arc::ptr_eq(&platform.display.setup, &renderer));
    Ok(())
}

#[test]
fn connect_returns_the_error_that_the_display_returns() {
    assert!(matches!(
        DisplayWithRenderer::<DisplayFailingToConnect>::connect(store_with(renderer_stand_in())),
        Err(DisplayWithRendererError::Display(DisplayFailed))
    ));
}

#[test]
fn serve_returns_the_error_that_the_display_returns() {
    let failing = DisplayWithRenderer {
        display: StandInDisplay {
            setup: renderer_stand_in(),
            served: Err(DisplayFailed),
        },
    };
    assert!(matches!(
        failing.serve(links()),
        Err(DisplayWithRendererError::Display(DisplayFailed))
    ));
}

#[test]
fn the_error_names_the_same_next_step_as_the_error_it_wraps() {
    assert_eq!(
        DisplayWithRendererError::Display(DisplayFailed).next_step(),
        DisplayFailed.next_step()
    );
}
