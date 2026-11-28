// SPDX-License-Identifier: GPL-3.0-only
use super::*;

const FONT_DIRECTORY: &str = "/fixture/fonts";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/font_list/tests")
        .join(name)
}

fn list_from(candidates: &[&str]) -> FontList {
    FontList::reading(
        candidates.iter().map(|name| fixture(name)).collect(),
        PathBuf::from(FONT_DIRECTORY),
    )
}

fn face(name: &str, index: u32) -> FaceFile {
    sloped(name, index, Slope::Upright)
}

fn sloped(name: &str, index: u32, slope: Slope) -> FaceFile {
    FaceFile {
        slope: Some(slope),
        ..FaceFile::new(Path::new(FONT_DIRECTORY).join(name), index)
    }
}

fn weighing(name: &str, weight: f32) -> FaceFile {
    FaceFile {
        settings: vec![AxisSetting {
            axis: AxisTag::WEIGHT,
            value: weight,
        }],
        ..face(name, 0)
    }
}

fn files_of(list: &FontList, family: &str) -> Result<Vec<FaceFile>, QueryFailure> {
    Ok((list.family_faces(family)?.into_iter().next())
        .map(|faces| faces.files)
        .unwrap_or_default())
}

#[test]
fn a_named_family_lists_its_faces_with_their_axis_settings_and_style_once_each_in_order()
-> Result<(), QueryFailure> {
    let list = list_from(&["absent.xml", "fonts.xml"]);
    let sans = [
        weighing("Sans-Regular.ttf", 400.0),
        weighing("Sans-Regular.ttf", 700.0),
        sloped("Sans-Italic.ttf", 0, Slope::Italic),
    ];
    assert_eq!(files_of(&list, "sans-serif")?, sans);
    Ok(())
}

#[test]
fn an_alias_lists_the_faces_of_the_family_it_names_with_its_weight() -> Result<(), QueryFailure> {
    let list = list_from(&["fonts.xml"]);
    let sans = list.family_faces("sans-serif")?.into_iter().next();
    let thin = list.family_faces("sans-serif-thin")?.into_iter().next();
    assert_eq!(files_of(&list, "plain")?, files_of(&list, "sans-serif")?);
    assert_eq!(
        thin.as_ref().map(|faces| &faces.files),
        sans.as_ref().map(|faces| &faces.files)
    );
    assert_eq!(
        thin.and_then(|faces| faces.weight),
        Some(FaceWeight::new(100.0))
    );
    assert_eq!(sans.and_then(|faces| faces.weight), None);
    Ok(())
}

#[test]
fn a_family_list_lists_the_faces_of_all_its_families_and_reports_a_font_with_a_broken_index()
-> Result<(), QueryFailure> {
    let list = list_from(&["fonts.xml"]);
    let wide = list.family_faces("wide")?.into_iter().next();
    let fixture = fixture("fonts.xml");
    assert_eq!(
        wide.as_ref().map(|faces| faces.files.as_slice()),
        Some(
            [
                face("SansWide-Regular.ttc", 2),
                face("SerifWide-Regular.ttc", 0)
            ]
            .as_slice()
        )
    );
    assert!(matches!(
        wide.map(|faces| faces.unusable).as_deref(),
        Some([QueryFailure::MalformedEntry { path, row: 21, .. }]) if *path == fixture
    ));
    Ok(())
}

#[test]
fn fallback_faces_follow_the_unnamed_families_in_order_and_their_language()
-> Result<(), QueryFailure> {
    let list = list_from(&["fonts.xml"]);
    let emoji = face("Emoji.ttf", 0);
    let japanese = [
        face("SerifWide-Regular.ttc", 0),
        face("SansWide-Regular.ttc", 0),
    ];
    let all: Vec<_> = [emoji].into_iter().chain(japanese.clone()).collect();
    assert_eq!(list.fallback_faces('a', None)?, all);
    assert_eq!(list.fallback_faces('a', Some("ja"))?, japanese);
    assert_eq!(list.fallback_faces('a', Some("j"))?, []);
    Ok(())
}

#[test]
fn unnamed_and_unknown_families_are_not_listed_by_name() -> Result<(), QueryFailure> {
    let list = list_from(&["fonts.xml"]);
    assert_eq!(list.family_faces("und-Zsye")?.len(), 0);
    assert_eq!(list.family_faces("Family Listed Nowhere")?.len(), 0);
    Ok(())
}

#[test]
fn a_phone_without_a_font_list_does_not_list_a_family() -> Result<(), QueryFailure> {
    assert!(
        list_from(&["absent.xml"])
            .family_faces("sans-serif")?
            .is_empty()
    );
    Ok(())
}

#[test]
fn a_malformed_font_list_fails_with_its_path_and_position() {
    let malformed = fixture("malformed.xml");
    assert!(matches!(
        list_from(&["malformed.xml"]).family_faces("sans-serif"),
        Err(QueryFailure::MalformedCatalog { path, row: 5, .. }) if path == malformed
    ));
}
