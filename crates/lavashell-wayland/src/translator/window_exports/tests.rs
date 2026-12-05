// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::native::NativeRole;
use crate::test_error::TestError;
use crate::translator::served_translator::ServedTranslator;
use lavashell_platform::{PlatformEvent, PlatformRequest, SurfaceRequest};
use lavashell_test_fixtures::issued_surface_id;

fn open_exported_window(served: &mut ServedTranslator, window: SurfaceId) -> Result<(), TestError> {
    let (wl, role) = served.window_role(window)?;
    assert!(matches!(
        role,
        NativeRole::Window {
            export: Some(_),
            ..
        }
    ));
    served.insert(window, wl, role);
    Ok(())
}

fn exported_windows(
    served: &ServedTranslator,
) -> Result<Vec<(SurfaceId, ExportedWindowIdentifier)>, TestError> {
    Ok((served.view.take_arrived()?.into_iter())
        .filter_map(|event| match event {
            PlatformEvent::Surface(surface, SurfaceEvent::WindowExported(identifier)) => {
                Some((surface, identifier))
            }
            _ => None,
        })
        .collect())
}

#[test]
fn an_identifier_exported_for_a_live_window_reaches_the_view() -> Result<(), TestError> {
    let window = issued_surface_id(1)?;
    let mut served = ServedTranslator::connect()?;
    open_exported_window(&mut served, window)?;
    let identifier = ExportedWindowIdentifier::wayland("abc123")?;
    served
        .translator
        .window_exported(window, identifier.clone());
    assert_eq!(exported_windows(&served)?, [(window, identifier)]);
    Ok(())
}

#[test]
fn an_identifier_exported_for_a_retired_or_unknown_surface_is_dropped() -> Result<(), TestError> {
    let window = issued_surface_id(1)?;
    let mut served = ServedTranslator::connect()?;
    open_exported_window(&mut served, window)?;
    let unknown = issued_surface_id(2)?;
    let destroy = PlatformRequest::Surface(SurfaceRequest::Destroy(window));
    served.translator.execute(destroy)?;
    let identifier = ExportedWindowIdentifier::wayland("abc123")?;
    served
        .translator
        .window_exported(window, identifier.clone());
    served.translator.window_exported(unknown, identifier);
    assert_eq!(exported_windows(&served)?, []);
    Ok(())
}
