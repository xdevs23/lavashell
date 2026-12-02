// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::native::NativeRole;
use crate::test_error::TestError;
use crate::translator::served_translator::ServedTranslator;
use lavashell_platform::{PlatformEvent, PlatformRequest, SurfaceRequest};

const WINDOW: SurfaceId = SurfaceId::numbered(1);
const UNKNOWN: SurfaceId = SurfaceId::numbered(2);

fn open_exported_window(served: &mut ServedTranslator) -> Result<(), TestError> {
    let (wl, role) = served.window_role(WINDOW)?;
    assert!(matches!(
        role,
        NativeRole::Window {
            export: Some(_),
            ..
        }
    ));
    served.insert(WINDOW, wl, role);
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
    let mut served = ServedTranslator::connect()?;
    open_exported_window(&mut served)?;
    let identifier = ExportedWindowIdentifier::wayland("abc123")?;
    served
        .translator
        .window_exported(WINDOW, identifier.clone());
    assert_eq!(exported_windows(&served)?, [(WINDOW, identifier)]);
    Ok(())
}

#[test]
fn an_identifier_exported_for_a_retired_or_unknown_surface_is_dropped() -> Result<(), TestError> {
    let mut served = ServedTranslator::connect()?;
    open_exported_window(&mut served)?;
    let destroy = PlatformRequest::Surface(SurfaceRequest::Destroy(WINDOW));
    served.translator.execute(destroy)?;
    let identifier = ExportedWindowIdentifier::wayland("abc123")?;
    served
        .translator
        .window_exported(WINDOW, identifier.clone());
    served.translator.window_exported(UNKNOWN, identifier);
    assert_eq!(exported_windows(&served)?, []);
    Ok(())
}
