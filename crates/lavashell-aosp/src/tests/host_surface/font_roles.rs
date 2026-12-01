// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::theme_fonts::{DrawnFamily, ThemedFamily, ThemedFont, face_file};
use lavashell_core::platform::{FontRole, RoleFont};
use lavashell_core::scene::FontWeight;
use lavashell_draw_fonts::{FaceBytes, FaceData, FaceFile, Slope};

const READING: &str = "custom.font.reading";
const TITLE_ALIAS: &str = "variable-title-large";

fn title_faces() -> Vec<FaceFile> {
    let bytes = FaceBytes::new(TITLE_ALIAS.as_bytes());
    vec![face_file(FaceData::Memory(bytes), 0, [], Slope::Upright)]
}

fn themed_configuration() -> HostConfiguration {
    let title = DrawnFamily {
        name: TITLE_ALIAS.to_owned(),
        faces: title_faces(),
    };
    HostConfiguration {
        themed_families: ThemedFamilies::from_fn(|role| match role {
            FontRole::Body => Some(ThemedFont {
                family: ThemedFamily::Named(READING.to_owned()),
                weight: FontWeight::NORMAL,
            }),
            FontRole::Title => Some(ThemedFont {
                family: ThemedFamily::Drawn(title.clone()),
                weight: FontWeight::MEDIUM,
            }),
            _ => None,
        }),
        ..configuration(ColorScheme::Light)
    }
}

#[test]
fn a_configuration_change_reports_the_font_roles_of_the_new_theme_and_serves_its_drawn_faces()
-> Result<(), TestError> {
    let (host, _main) = host_with(configuration(ColorScheme::Light))?;
    host.configuration_changed(themed_configuration());
    let (requests, received) = mailbox();
    drop(requests);
    let (reports, _sent, kept) = reports();
    let drawn = host.serve(|link| {
        let drawn = link.drawn_font_families();
        let served = link.serve(
            PlatformLinks {
                reports,
                requests: received,
            },
            None,
        );
        served.map(|()| drawn)
    })??;
    let reported = values_of(&kept.take(), &FONT_ROLES);
    let Some(Reported::Value(themed)) = reported.get(1) else {
        return Err(TestError::Unreported("font roles of the changed theme"));
    };
    let title = &themed.get(FontRole::Title).family;
    let expected = (FontRoles::default())
        .with(FontRole::Body, &RoleFont::new(READING))
        .with(
            FontRole::Title,
            &RoleFont::new(title.clone()).weight(FontWeight::MEDIUM),
        );
    assert_eq!(
        reported,
        [FontRoles::default(), expected].map(Reported::Value)
    );
    let served: Vec<_> = (drawn.family_faces(title).into_iter().flatten())
        .map(|family| family.files)
        .collect();
    assert_eq!(served, [title_faces()]);
    Ok(())
}
