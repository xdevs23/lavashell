// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use lavashell_core::geometry::Size;
use lavashell_core::panel::{
    AxisPlacement, ContentSize, ExclusiveZone, Extent, LayerLayout, LayerLevel, LayerMargins,
    PanelGeometry,
};
use lavashell_platform::KeyboardMode;

const KNOWN: OutputId = OutputId(1);
const UNKNOWN: OutputId = OutputId(2);
const KNOWN_OUTPUT: &str = "known output";

fn find_known(output: OutputId) -> Option<&'static str> {
    (output == KNOWN).then_some(KNOWN_OUTPUT)
}

fn panel_on(output: Option<OutputId>) -> Result<PanelRole, TestError> {
    let layout = LayerLayout {
        margins: LayerMargins::default(),
        horizontal: AxisPlacement::Fill,
        vertical: AxisPlacement::Start(Extent::Content),
        exclusive_zone: ExclusiveZone::LayerExtent,
    };
    Ok(PanelRole {
        output,
        level: LayerLevel::Top,
        namespace: "bar".to_owned(),
        geometry: PanelGeometry::of(layout, ContentSize::try_from(Size::ZERO)?),
        keyboard: KeyboardMode::Off,
    })
}

#[test]
fn a_window_is_placed_without_an_output() {
    let window = WindowRole {
        title: "window".to_owned(),
        app_id: "test.app".to_owned(),
        min_size: None,
        fullscreen: false,
        draws_decorations: true,
    };
    let role = Role::Window(window.clone());
    assert_eq!(
        PlacedRole::place(&role, find_known),
        Ok(PlacedRole::Window(&window))
    );
}

#[test]
fn a_panel_is_placed_on_its_known_output_or_on_none_it_names() -> Result<(), TestError> {
    let on_known = panel_on(Some(KNOWN))?;
    let anywhere = panel_on(None)?;
    assert_eq!(
        PlacedRole::place(&Role::Panel(on_known.clone()), find_known),
        Ok(PlacedRole::Panel(&on_known, Some(KNOWN_OUTPUT)))
    );
    assert_eq!(
        PlacedRole::place(&Role::Panel(anywhere.clone()), find_known),
        Ok(PlacedRole::Panel(&anywhere, None))
    );
    Ok(())
}

#[test]
fn a_panel_on_an_unknown_output_is_refused_as_an_unknown_output() -> Result<(), TestError> {
    let role = Role::Panel(panel_on(Some(UNKNOWN))?);
    assert_eq!(
        PlacedRole::place(&role, find_known),
        Err(CreateRefusal::UnknownOutput(UNKNOWN))
    );
    Ok(())
}

#[test]
fn a_lock_surface_is_placed_on_its_known_output_and_refused_on_an_unknown_one() {
    assert_eq!(
        PlacedRole::place(&Role::Lock { output: KNOWN }, find_known),
        Ok(PlacedRole::Lock(KNOWN_OUTPUT))
    );
    assert_eq!(
        PlacedRole::place(&Role::Lock { output: UNKNOWN }, find_known),
        Err(CreateRefusal::UnknownOutput(UNKNOWN))
    );
}
