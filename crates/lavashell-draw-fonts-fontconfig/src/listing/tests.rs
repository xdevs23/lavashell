// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw_fonts::{
    FaceId, FaceStyle, FontError, FontFace, FontInstance, FontSet, Lookup, SystemFonts,
};
use lavashell_store::Store;
use lavashell_test_fixtures::child_test::{self, ChildTestError};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

const NO_FONT_MAPS: char = '\u{10FFFD}';
const STATIC_FONTS: &str = "LAVASHELL_TEST_STATIC_FONTS";

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Query(#[from] QueryFailure),
    #[error(transparent)]
    Fontconfig(#[from] FontconfigError),
    #[error(transparent)]
    Font(#[from] FontError),
    #[error(transparent)]
    Read(#[from] std::io::Error),
    #[error(transparent)]
    ChildTest(#[from] ChildTestError),
    #[error("fontconfig cannot start")]
    Start,
    #[error("the development shell does not set {0}")]
    UnsetVariable(&'static str),
    #[error("the test font path {0} names no file")]
    NoFileName(PathBuf),
}

fn files_of(family: &str) -> Result<Vec<FaceFile>, TestError> {
    Ok(FontconfigFonts
        .family_faces(family)?
        .map(|faces| faces.files)
        .unwrap_or_default())
}

#[test]
fn the_sans_serif_family_of_the_configuration_has_faces_that_decode() -> Result<(), TestError> {
    let files = files_of("sans-serif")?;
    assert_ne!(files, []);
    for file in &files {
        let _decoded_face_is_not_needed = FontFace::new(std::fs::read(&file.path)?, file.index)?;
    }
    Ok(())
}

#[test]
fn a_family_that_is_neither_installed_nor_generic_is_not_listed() -> Result<(), TestError> {
    assert!(
        FontconfigFonts
            .family_faces("Family Installed Nowhere")?
            .is_none()
    );
    assert!(FontconfigFonts.family_faces("sans\0serif")?.is_none());
    Ok(())
}

#[test]
fn a_configured_alias_lists_the_family_it_binds_and_an_unbound_name_stays_absent()
-> Result<(), TestError> {
    if child_test::running_as_child() {
        let bound = files_of("Bound Sans")?;
        assert_ne!(bound, []);
        assert_eq!(files_of("Aliased Sans")?, bound);
        assert!(FontconfigFonts.family_faces("Unbound Sans")?.is_none());
        return Ok(());
    }
    run_with_configuration("aliases.xml")
}

#[test]
fn an_alias_bound_to_exactly_the_default_family_lists_its_faces_and_an_unbound_name_stays_absent()
-> Result<(), TestError> {
    if child_test::running_as_child() {
        let fontconfig = Fontconfig::new().ok_or(TestError::Start)?;
        let mut unnamed = Pattern::new(&fontconfig)?;
        assert_eq!(
            unnamed.font_match()?.get_string(FC_FAMILY)?,
            "Unnamed Default Sans"
        );
        let default_faces = files_of("Unnamed Default Sans")?;
        assert_ne!(default_faces, []);
        assert_eq!(files_of("Default Alias Sans")?, default_faces);
        assert!(FontconfigFonts.family_faces("Unbound Sans")?.is_none());
        return Ok(());
    }
    run_with_configuration("aliases.xml")
}

#[test]
fn an_alias_of_sans_serif_that_the_appended_sans_serif_of_every_list_hides_draws_before_serif()
-> Result<(), TestError> {
    if child_test::running_as_child() {
        let fonts = registered_font_set();
        let sans_serif = first_drawn_face(&fonts, &["Unnamed Default Sans"]);
        assert_ne!(first_drawn_face(&fonts, &["serif"]), sans_serif);
        assert_eq!(
            first_drawn_face(&fonts, &["Sans-Serif Alias", "serif"]),
            sans_serif
        );
        return Ok(());
    }
    run_with_configuration("aliases.xml")
}

fn registered_font_set() -> FontSet {
    let mut store = Store::default();
    crate::register::register(&mut store);
    FontSet::new(BTreeMap::new(), SystemFonts::registered_in(&store))
}

fn first_drawn_face(fonts: &FontSet, families: &[&str]) -> Option<FaceId> {
    let Lookup { found, failures } = fonts.fallback(families, FaceStyle::default());
    assert_eq!(failures.len(), 0);
    found.first().map(FontInstance::id)
}

#[test]
fn a_weakly_bound_alias_draws_after_the_strongly_requested_families_and_before_the_default_family()
-> Result<(), TestError> {
    if child_test::running_as_child() {
        let fonts = registered_font_set();
        let bound_sans = first_drawn_face(&fonts, &["Bound Sans"]);
        let default_sans = first_drawn_face(&fonts, &["Unnamed Default Sans"]);
        assert_ne!(bound_sans, default_sans);
        assert_eq!(
            first_drawn_face(&fonts, &["Weak Alias", "Unnamed Default Sans"]),
            default_sans
        );
        assert_eq!(first_drawn_face(&fonts, &["Weak Alias"]), bound_sans);
        return Ok(());
    }
    run_with_configuration("aliases.xml")
}

#[test]
fn an_alias_bound_only_at_the_end_of_the_list_draws_after_the_next_requested_family_and_before_the_default_family()
-> Result<(), TestError> {
    if child_test::running_as_child() {
        let fonts = registered_font_set();
        let bound_sans = first_drawn_face(&fonts, &["Bound Sans"]);
        let default_sans = first_drawn_face(&fonts, &["Unnamed Default Sans"]);
        assert_ne!(bound_sans, default_sans);
        assert_eq!(
            first_drawn_face(&fonts, &["Defaulting Sans", "Unnamed Default Sans"]),
            default_sans
        );
        assert_eq!(first_drawn_face(&fonts, &["Defaulting Sans"]), bound_sans);
        return Ok(());
    }
    run_with_configuration("aliases.xml")
}

#[test]
fn a_weak_alias_appended_after_the_family_every_list_gets_draws_the_default_family()
-> Result<(), TestError> {
    if child_test::running_as_child() {
        let fonts = registered_font_set();
        let default_sans = first_drawn_face(&fonts, &["Unnamed Default Sans"]);
        assert_ne!(first_drawn_face(&fonts, &["Bound Sans"]), default_sans);
        assert_eq!(
            first_drawn_face(&fonts, &["Late Defaulting Sans"]),
            default_sans
        );
        return Ok(());
    }
    run_with_configuration("aliases.xml")
}

#[test]
fn a_strong_alias_appended_after_the_list_draws_before_a_weak_alias_in_the_list()
-> Result<(), TestError> {
    if child_test::running_as_child() {
        let fonts = registered_font_set();
        let bound_sans = first_drawn_face(&fonts, &["Bound Sans"]);
        assert_ne!(
            first_drawn_face(&fonts, &["Weak Default Alias"]),
            bound_sans
        );
        assert_eq!(
            first_drawn_face(&fonts, &["Weak Default Alias", "Strong Defaulting Sans"]),
            bound_sans
        );
        return Ok(());
    }
    run_with_configuration("aliases.xml")
}

#[test]
fn a_family_an_alias_appends_strongly_binds_although_every_list_gets_it_weakly()
-> Result<(), TestError> {
    if child_test::running_as_child() {
        let fonts = registered_font_set();
        let default_sans = first_drawn_face(&fonts, &["Unnamed Default Sans"]);
        assert_ne!(first_drawn_face(&fonts, &["sans-serif"]), default_sans);
        assert_eq!(
            first_drawn_face(&fonts, &["Strong Defaulting Sans"]),
            default_sans
        );
        return Ok(());
    }
    run_with_configuration("strongly-defaulting.xml")
}

#[test]
fn an_installed_family_whose_configuration_prefers_another_family_draws_the_preferred_family()
-> Result<(), TestError> {
    if child_test::running_as_child() {
        let preferred = files_of("Preferred Sans")?;
        assert_ne!(preferred, []);
        assert_eq!(files_of("Installed Sans")?, preferred);
        return Ok(());
    }
    run_with_configuration("preferring.xml")
}

#[test]
fn an_installed_family_whose_configuration_weakly_prefers_another_family_draws_its_own_faces()
-> Result<(), TestError> {
    if child_test::running_as_child() {
        let installed = files_of("Installed Sans")?;
        assert_ne!(installed, []);
        assert_ne!(installed, files_of("Preferred Sans")?);
        return Ok(());
    }
    run_with_configuration("weakly-preferring.xml")
}

#[test]
fn a_generic_family_without_installed_faces_does_not_draw_the_family_appended_after_the_list()
-> Result<(), TestError> {
    if child_test::running_as_child() {
        let fonts = registered_font_set();
        assert_eq!(
            first_drawn_face(&fonts, &["cursive", "Bound Sans"]),
            first_drawn_face(&fonts, &["Bound Sans"])
        );
        return Ok(());
    }
    run_with_configuration("aliases.xml")
}

#[test]
fn a_family_prepended_to_every_list_neither_binds_an_unknown_name_nor_stands_for_an_alias()
-> Result<(), TestError> {
    if child_test::running_as_child() {
        let prepended = files_of("Prepended Sans")?;
        assert_ne!(prepended, []);
        assert!(FontconfigFonts.family_faces("Unbound Sans")?.is_none());
        let aliased = files_of("Aliased Sans")?;
        assert_eq!(aliased, files_of("Bound Sans")?);
        assert_ne!(aliased, prepended);
        return Ok(());
    }
    run_with_configuration("prepending.xml")
}

fn run_with_configuration(file: &str) -> Result<(), TestError> {
    let fonts = linked_static_fonts()?;
    let configuration = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/listing/tests")
        .join(file);
    child_test::run_in_child(|command| {
        let _configured_command = command
            .current_dir(fonts.path())
            .env("FONTCONFIG_FILE", configuration);
    })?;
    Ok(())
}

fn linked_static_fonts() -> Result<TempDir, TestError> {
    let paths = std::env::var_os(STATIC_FONTS).ok_or(TestError::UnsetVariable(STATIC_FONTS))?;
    let directory = tempfile::tempdir()?;
    for path in std::env::split_paths(&paths) {
        let name = (path.file_name()).ok_or_else(|| TestError::NoFileName(path.clone()))?;
        std::os::unix::fs::symlink(&path, directory.path().join(name))?;
    }
    Ok(directory)
}

#[test]
fn a_character_lists_faces_that_decode_and_a_character_no_font_maps_lists_none()
-> Result<(), TestError> {
    let covering = FontconfigFonts.fallback_faces('a', Some("en"))?;
    let first = covering.first().ok_or(TestError::Start)?;
    let face = FontFace::new(std::fs::read(&first.path)?, first.index)?;
    assert_ne!(face.data(), []);
    assert_eq!(FontconfigFonts.fallback_faces(NO_FONT_MAPS, None)?, []);
    Ok(())
}

#[test]
fn the_face_index_splits_into_the_face_and_the_named_instance() {
    assert_eq!(face_and_instance((3 << 16) | 2), (2, Some(2)));
    assert_eq!(face_and_instance(0), (0, None));
}
