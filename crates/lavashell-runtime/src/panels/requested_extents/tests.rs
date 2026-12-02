// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use lavashell_core::panel::{ContentSize, ExclusiveZone, Extent, LayerLayout, LayerMargins};
use lavashell_core::units::DpExt;

#[test]
fn a_surface_takes_the_requested_length_along_each_axis_the_panel_sizes_itself()
-> Result<(), TestError> {
    let layout = LayerLayout {
        horizontal: AxisPlacement::Fill,
        vertical: AxisPlacement::Start(Extent::dp(400.dp())?),
        exclusive_zone: ExclusiveZone::IgnoreOthers,
        margins: LayerMargins::default(),
    };
    let content = ContentSize::try_from(Size::ZERO)?;
    let bar = RequestedExtents::of(PanelGeometry::of(layout, content));
    let current = Size::new(1920.dp(), 36.dp());
    assert_eq!(bar.surface_size(current), Size::new(1920.dp(), 400.dp()));
    Ok(())
}
