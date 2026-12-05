// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use crate::translator::served_translator::ServedTranslator;
use lavashell_core::geometry::Size;
use lavashell_core::panel::{
    AxisPlacement, ContentSize, ExclusiveZone, Extent, LayerLayout, LayerMargins, PanelGeometry,
};
use lavashell_core::units::DpExt;
use lavashell_platform::{PlatformEvent, PlatformRequest, SurfaceRequest};
use lavashell_test_fixtures::issued_surface_id;

fn pill() -> Result<PanelGeometry, TestError> {
    let layout = LayerLayout {
        margins: LayerMargins::default(),
        horizontal: AxisPlacement::End(Extent::Content),
        vertical: AxisPlacement::Start(Extent::Content),
        exclusive_zone: ExclusiveZone::IgnoreOthers,
    };
    let content = ContentSize::try_from(Size::new(174.dp(), 48.dp()))?;
    Ok(PanelGeometry::of(layout, content))
}

fn sync_done(
    served: &mut ServedTranslator,
    panel: SurfaceId,
    geometry: PanelGeometry,
) -> Result<Vec<(SurfaceId, SurfaceEvent)>, TestError> {
    let translator = &mut served.translator;
    let sync = || PanelSync {
        surface: panel,
        geometry,
    };
    let (connection, qh) = (translator.connection.clone(), translator.qh.clone());
    let callback = connection.display().sync(&qh, sync());
    let done = wl_callback::Event::Done { callback_data: 0 };
    <Translator as Dispatch<WlCallback, PanelSync>>::event(
        translator,
        &callback,
        done,
        &sync(),
        &connection,
        &qh,
    );
    Ok((served.view.take_arrived()?.into_iter())
        .filter_map(|event| match event {
            PlatformEvent::Surface(surface, event) => Some((surface, event)),
            _ => None,
        })
        .collect())
}

#[test]
fn the_end_of_a_roundtrip_after_a_committed_layout_reports_the_layout_applied()
-> Result<(), TestError> {
    let panel = issued_surface_id(1)?;
    let mut served = ServedTranslator::connect()?;
    served.open_window(panel)?;
    let applied = SurfaceEvent::PanelApplied(pill()?);
    assert_eq!(sync_done(&mut served, panel, pill()?)?, [(panel, applied)]);
    Ok(())
}

#[test]
fn the_end_of_a_roundtrip_for_a_retired_surface_reports_nothing() -> Result<(), TestError> {
    let panel = issued_surface_id(1)?;
    let mut served = ServedTranslator::connect()?;
    served.open_window(panel)?;
    let destroy = PlatformRequest::Surface(SurfaceRequest::Destroy(panel));
    served.translator.execute(destroy)?;
    let _destroy_reports_are_not_under_test = served.view.take_arrived()?;
    assert_eq!(sync_done(&mut served, panel, pill()?)?, []);
    Ok(())
}
