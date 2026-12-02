// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::set::ChainedFamily;
use lavashell_store::Store;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const VARIABLE_FONT: &str = "LAVASHELL_TEST_FONT";
const STATIC_FONTS: &str = "LAVASHELL_TEST_STATIC_FONTS";
const WEB_FONT_PACKAGES: &str = "LAVASHELL_EXAMPLE_NODE_MODULES";
const NO_FONT_MAPS: char = '\u{10FFFD}';
const WOFF_HEADER: usize = 44;
const WOFF_TABLE_ENTRY: usize = 20;
const SFNT_HEADER: usize = 12;
const SFNT_TABLE_RECORD: usize = 16;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error("the development shell does not set {0}")]
    UnsetVariable(&'static str),
    #[error("the test font is not an sfnt font")]
    NotAnSfnt,
    #[error(transparent)]
    Font(#[from] FontError),
    #[error(transparent)]
    Read(#[from] std::io::Error),
    #[error(transparent)]
    Number(#[from] std::num::TryFromIntError),
}

#[derive(Default)]
struct ListedFaces {
    families: BTreeMap<&'static str, Vec<FamilyFaces>>,
    covering: Vec<FaceFile>,
    fallback_queries: AtomicUsize,
}

struct FailingSource;

impl FontSource for ListedFaces {
    fn family_faces(&self, family: &str) -> Result<Vec<FamilyFaces>, QueryFailure> {
        Ok(self.families.get(family).cloned().unwrap_or_default())
    }

    fn fallback_faces(&self, _: char, _: Option<&str>) -> Result<Vec<FaceFile>, QueryFailure> {
        let _queries_before = self.fallback_queries.fetch_add(1, Ordering::Relaxed);
        Ok(self.covering.clone())
    }
}

impl FontSource for FailingSource {
    fn family_faces(&self, _: &str) -> Result<Vec<FamilyFaces>, QueryFailure> {
        Err(QueryFailure::Unavailable)
    }

    fn fallback_faces(&self, _: char, _: Option<&str>) -> Result<Vec<FaceFile>, QueryFailure> {
        Err(QueryFailure::Unavailable)
    }
}

fn font_paths(variable: &'static str) -> Result<Vec<PathBuf>, TestError> {
    let paths = std::env::var_os(variable).ok_or(TestError::UnsetVariable(variable))?;
    Ok(std::env::split_paths(&paths).collect())
}

fn face_files(variable: &'static str) -> Result<Vec<FaceFile>, TestError> {
    Ok((font_paths(variable)?.into_iter())
        .map(|path| FaceFile::new(path, 0))
        .collect())
}

fn listed(files: Vec<FaceFile>) -> FamilyFaces {
    FamilyFaces {
        files,
        ..FamilyFaces::default()
    }
}

fn read_faces(variable: &'static str) -> Result<Vec<FontFace>, TestError> {
    Ok((face_files(variable)?.iter())
        .map(FontFace::read)
        .collect::<Result<_, _>>()?)
}

fn registered(name: &str, variable: &'static str) -> Result<FontSet, TestError> {
    let families = BTreeMap::from([(name.to_owned(), read_faces(variable)?)]);
    Ok(FontSet::new(families, SystemFonts::default()))
}

fn system_fonts(source: impl FontSource + 'static) -> SystemFonts {
    let mut store = Store::default();
    add_source(&mut store, Arc::new(source));
    SystemFonts::registered_in(&store)
}

fn weighing(weight: FaceWeight) -> FaceStyle {
    FaceStyle {
        weight,
        ..FaceStyle::default()
    }
}

fn instance_weight(fonts: &FontSet, family: &str, weight: FaceWeight) -> Option<FaceWeight> {
    let found = fonts.family(family).found?;
    found.instance(weighing(weight)).map(|face| face.weight())
}

fn web_font(file: &str) -> Result<Vec<u8>, TestError> {
    let packages =
        std::env::var_os(WEB_FONT_PACKAGES).ok_or(TestError::UnsetVariable(WEB_FONT_PACKAGES))?;
    Ok(std::fs::read(
        PathBuf::from(packages)
            .join("@fontsource-variable/dm-sans/files")
            .join(file),
    )?)
}

fn be32(value: usize) -> Result<[u8; 4], TestError> {
    Ok(u32::try_from(value)?.to_be_bytes())
}

fn woff_of(sfnt: &[u8]) -> Result<Vec<u8>, TestError> {
    let font = skrifa::FontRef::new(sfnt).map_err(|_not_an_sfnt| TestError::NotAnSfnt)?;
    let records = font.table_directory().table_records();
    let mut entries = Vec::new();
    let mut tables = Vec::new();
    for record in records {
        let start = usize::try_from(record.offset())?;
        let table = sfnt
            .get(start..start + usize::try_from(record.length())?)
            .ok_or(TestError::NotAnSfnt)?;
        let offset = WOFF_HEADER + WOFF_TABLE_ENTRY * records.len() + tables.len();
        entries.extend(record.tag().to_be_bytes());
        entries.extend(be32(offset)?);
        entries.extend(be32(table.len())?);
        entries.extend(be32(table.len())?);
        entries.extend(record.checksum().to_be_bytes());
        tables.extend(table);
        tables.resize(tables.len().next_multiple_of(4), 0);
    }
    let sfnt_size = SFNT_HEADER + SFNT_TABLE_RECORD * records.len() + tables.len();
    let mut woff = b"wOFF".to_vec();
    woff.extend(sfnt.get(..4).ok_or(TestError::NotAnSfnt)?);
    woff.extend(be32(WOFF_HEADER + entries.len() + tables.len())?);
    woff.extend(u16::try_from(records.len())?.to_be_bytes());
    woff.extend([0, 0]);
    woff.extend(be32(sfnt_size)?);
    woff.extend([0, 1, 0, 0]);
    woff.extend([0; 20]);
    woff.extend(entries);
    woff.extend(tables);
    Ok(woff)
}

#[test]
fn a_family_instances_a_variable_face_at_the_requested_weight() -> Result<(), TestError> {
    let fonts = registered("probe", VARIABLE_FONT)?;
    let family = fonts.family("probe").found;
    let instance = family.and_then(|family| family.instance(weighing(FaceWeight::new(550.0))));
    assert_eq!(
        instance.as_ref().map(FontInstance::weight),
        Some(FaceWeight::new(550.0))
    );
    let location = instance.as_ref().map(FontInstance::location);
    assert!(
        location.is_some_and(|location| location.contains(&AxisSetting {
            axis: AxisTag::WEIGHT,
            value: 550.0
        }))
    );
    Ok(())
}

#[test]
fn the_font_of_an_instance_draws_at_the_location_of_the_instance() -> Result<(), TestError> {
    let fonts = registered("probe", VARIABLE_FONT)?;
    let family = fonts.family("probe").found;
    let advance = |weight| {
        let font = (family.as_ref())
            .and_then(|family| family.instance(weighing(FaceWeight::new(weight))))
            .map(|instance| instance.font())?;
        let glyph = font.charmap().map_unicode('W')?;
        Some(font.glyph_metrics().h_advance(glyph))
    };
    let (regular, heavy) = (advance(400.0), advance(800.0));
    assert!(regular.is_some() && heavy.is_some());
    assert!(regular < heavy, "{regular:?} {heavy:?}");
    Ok(())
}

#[test]
fn an_instance_at_the_default_weight_of_a_variable_face_leaves_the_weight_axis_unset()
-> Result<(), TestError> {
    let faces = read_faces(VARIABLE_FONT)?;
    let font = (faces.first().map(FontFace::data))
        .and_then(|data| skrifa::FontRef::new(data).ok())
        .ok_or(TestError::NotAnSfnt)?;
    let default_weight = (skrifa::MetadataProvider::axes(&font)
        .get_by_tag(skrifa::Tag::new(&AxisTag::WEIGHT.0)))
    .map(|axis| axis.default_value())
    .ok_or(TestError::NotAnSfnt)?;
    let fonts = registered("probe", VARIABLE_FONT)?;
    let family = fonts.family("probe").found;
    let instance =
        family.and_then(|family| family.instance(weighing(FaceWeight::new(default_weight))));
    assert_eq!(
        instance.as_ref().map(FontInstance::weight),
        Some(FaceWeight::new(default_weight))
    );
    assert!(
        (instance.iter().flat_map(FontInstance::location))
            .all(|setting| setting.axis != AxisTag::WEIGHT)
    );
    Ok(())
}

#[test]
fn static_faces_match_the_closest_weight() -> Result<(), TestError> {
    let fonts = registered("probe", STATIC_FONTS)?;
    let weight = |wanted| instance_weight(&fonts, "probe", wanted);
    assert_eq!(weight(FaceWeight::MEDIUM), Some(FaceWeight::NORMAL));
    assert_eq!(weight(FaceWeight::new(600.0)), Some(FaceWeight::BOLD));
    assert_eq!(weight(FaceWeight::new(300.0)), Some(FaceWeight::NORMAL));
    let family = fonts.family("probe").found;
    assert!(
        (family.and_then(|family| family.instance(FaceStyle::default())))
            .is_some_and(|face| face.location().is_empty())
    );
    Ok(())
}

#[test]
fn a_face_keeps_the_axis_settings_its_file_lists() -> Result<(), TestError> {
    let bold = AxisSetting {
        axis: AxisTag::WEIGHT,
        value: 700.0,
    };
    let files = (face_files(VARIABLE_FONT)?.into_iter())
        .map(|file| FaceFile {
            settings: vec![bold],
            ..file
        })
        .collect();
    let source = ListedFaces {
        families: BTreeMap::from([("probe", vec![listed(files)])]),
        ..ListedFaces::default()
    };
    let fonts = FontSet::new(BTreeMap::new(), system_fonts(source));
    let family = fonts.family("probe").found;
    let instance = family.and_then(|family| family.instance(FaceStyle::default()));
    assert_eq!(
        instance.as_ref().map(FontInstance::weight),
        Some(FaceWeight::BOLD)
    );
    let weights: Vec<_> = (instance.iter().flat_map(FontInstance::location))
        .filter(|setting| setting.axis == AxisTag::WEIGHT)
        .collect();
    assert_eq!(weights, [&bold]);
    Ok(())
}

#[test]
fn a_face_its_file_lists_as_italic_answers_italic_requests_and_not_upright_ones()
-> Result<(), TestError> {
    let files = (face_files(VARIABLE_FONT)?.into_iter())
        .flat_map(|file| {
            [Slope::Italic, Slope::Upright].map(|slope| FaceFile {
                slope: Some(slope),
                ..file.clone()
            })
        })
        .collect();
    let source = ListedFaces {
        families: BTreeMap::from([("probe", vec![listed(files)])]),
        ..ListedFaces::default()
    };
    let fonts = FontSet::new(BTreeMap::new(), system_fonts(source));
    let family = fonts.family("probe").found;
    let answer_for = |slope| {
        (family.as_ref())
            .and_then(|family| {
                family.instance(FaceStyle {
                    slope,
                    ..FaceStyle::default()
                })
            })
            .map(|instance| (instance.id(), instance.slope()))
    };
    let italic = answer_for(Slope::Italic);
    let upright = answer_for(Slope::Upright);
    assert_eq!(italic.map(|(_, slope)| slope), Some(Slope::Italic));
    assert_eq!(upright.map(|(_, slope)| slope), Some(Slope::Upright));
    assert_ne!(italic.map(|(id, _)| id), upright.map(|(id, _)| id));
    Ok(())
}

fn at_weight(file: &FaceFile, weight: f32) -> FaceFile {
    FaceFile {
        settings: vec![AxisSetting {
            axis: AxisTag::WEIGHT,
            value: weight,
        }],
        ..file.clone()
    }
}

fn listed_family(faces: FamilyFaces) -> FontSet {
    let source = ListedFaces {
        families: BTreeMap::from([("probe", vec![faces])]),
        ..ListedFaces::default()
    };
    FontSet::new(BTreeMap::new(), system_fonts(source))
}

fn weights(values: &[f32]) -> Vec<std::ops::RangeInclusive<FaceWeight>> {
    (values.iter())
        .map(|&value| FaceWeight::new(value)..=FaceWeight::new(value))
        .collect()
}

#[test]
fn a_variable_face_listed_beside_its_named_weights_shows_every_weight_its_axis_covers()
-> Result<(), TestError> {
    let named_without_the_default = [100.0, 200.0, 300.0, 500.0, 600.0, 700.0, 800.0, 900.0];
    let master = face_files(VARIABLE_FONT)?
        .into_iter()
        .next()
        .ok_or(TestError::UnsetVariable(VARIABLE_FONT))?;
    let files = std::iter::once(master.clone())
        .chain(named_without_the_default.map(|weight| at_weight(&master, weight)))
        .collect();
    let fonts = listed_family(listed(files));
    let family = fonts.family("probe").found;
    let shown = family
        .as_ref()
        .map(|family| family.face_weights(Slope::Upright));
    let mut expected = vec![FaceWeight::new(100.0)..=FaceWeight::new(900.0)];
    expected.extend(weights(&named_without_the_default));
    assert_eq!(shown, Some(expected));
    for wanted in [FaceWeight::NORMAL, FaceWeight::new(560.0)] {
        let instance = (family.as_ref()).and_then(|family| family.instance(weighing(wanted)));
        assert_eq!(
            instance
                .as_ref()
                .map(|instance| (instance.id(), instance.weight())),
            Some((FaceId::system(0), wanted))
        );
    }
    let at_560 = (family.as_ref())
        .and_then(|family| family.instance(weighing(FaceWeight::new(560.0))))
        .map(|instance| instance.location().to_vec());
    assert!(
        at_560.is_some_and(|location| location.contains(&AxisSetting {
            axis: AxisTag::WEIGHT,
            value: 560.0
        }))
    );
    Ok(())
}

#[test]
fn the_weights_a_family_shows_for_a_slope_come_from_the_faces_matched_for_that_slope()
-> Result<(), TestError> {
    let files = face_files(VARIABLE_FONT)?;
    let italic_bold = files.iter().map(|file| FaceFile {
        slope: Some(Slope::Italic),
        ..at_weight(file, FaceWeight::BOLD.value())
    });
    let upright = files.iter().map(|file| FaceFile {
        slope: Some(Slope::Upright),
        ..file.clone()
    });
    let fonts = listed_family(listed(italic_bold.chain(upright).collect()));
    let family = fonts.family("probe").found;
    let shown = |slope| family.as_ref().map(|family| family.face_weights(slope));
    assert_eq!(
        shown(Slope::Upright),
        Some(vec![FaceWeight::new(100.0)..=FaceWeight::new(900.0)])
    );
    assert_eq!(shown(Slope::Italic), Some(weights(&[700.0])));
    assert_eq!(shown(Slope::Oblique), Some(weights(&[700.0])));
    Ok(())
}

#[test]
fn a_family_held_at_one_weight_shows_only_that_weight() -> Result<(), TestError> {
    let fonts = listed_family(FamilyFaces {
        weight: Some(FaceWeight::BOLD),
        ..listed(face_files(VARIABLE_FONT)?)
    });
    let family = fonts.family("probe").found;
    assert_eq!(
        family.map(|family| family.face_weights(Slope::Upright)),
        Some(weights(&[700.0]))
    );
    Ok(())
}

#[test]
fn fallback_draws_the_named_families_in_order_then_the_default_family() -> Result<(), TestError> {
    let source = ListedFaces {
        families: BTreeMap::from([(
            GenericFamily::SansSerif.name(),
            vec![listed(face_files(VARIABLE_FONT)?)],
        )]),
        ..ListedFaces::default()
    };
    let registered = BTreeMap::from([("probe".to_owned(), read_faces(STATIC_FONTS)?)]);
    let fonts = FontSet::new(registered, system_fonts(source));
    let fallback = fonts.fallback(&["missing", "probe"], weighing(FaceWeight::new(600.0)));
    let weights: Vec<_> = fallback.found.iter().map(FontInstance::weight).collect();
    assert_eq!(weights, [FaceWeight::BOLD]);
    assert!(matches!(
        fonts.fallback_chain(&["missing", "probe"]).found.as_slice(),
        [ChainedFamily::Registered(_), ChainedFamily::Listed(_)]
    ));
    assert_eq!(fonts.family("missing").found.map(|_| ()), None);
    let fallback = fonts.fallback(&["sans-serif", "probe"], weighing(FaceWeight::BOLD));
    let bold = AxisSetting {
        axis: AxisTag::WEIGHT,
        value: FaceWeight::BOLD.value(),
    };
    assert!((fallback.found.first()).is_some_and(|first| first.location().contains(&bold)));
    Ok(())
}

#[test]
fn a_family_two_names_bind_is_chained_once() -> Result<(), TestError> {
    let source = ListedFaces {
        families: BTreeMap::from([
            ("first", vec![listed(face_files(VARIABLE_FONT)?)]),
            ("second", vec![listed(face_files(VARIABLE_FONT)?)]),
        ]),
        ..ListedFaces::default()
    };
    let fonts = FontSet::new(BTreeMap::new(), system_fonts(source));
    assert_eq!(fonts.fallback_chain(&["first", "second"]).found.len(), 1);
    Ok(())
}

#[test]
fn fallback_chains_strong_families_then_weak_ones_each_by_place_then_the_default_family()
-> Result<(), TestError> {
    let tiers = [
        (
            "strong before",
            100.0,
            BindingStrength::Strong,
            BindingPlace::BeforeEveryList,
        ),
        (
            "strong in",
            200.0,
            BindingStrength::Strong,
            BindingPlace::InList,
        ),
        (
            "strong after",
            300.0,
            BindingStrength::Strong,
            BindingPlace::AfterList,
        ),
        (
            "strong at end",
            400.0,
            BindingStrength::Strong,
            BindingPlace::AtEndOfEveryList,
        ),
        (
            "weak before",
            500.0,
            BindingStrength::Weak,
            BindingPlace::BeforeEveryList,
        ),
        (
            "weak in",
            600.0,
            BindingStrength::Weak,
            BindingPlace::InList,
        ),
        (
            "weak after",
            700.0,
            BindingStrength::Weak,
            BindingPlace::AfterList,
        ),
        (
            "weak at end",
            800.0,
            BindingStrength::Weak,
            BindingPlace::AtEndOfEveryList,
        ),
    ];
    let families = (tiers.iter())
        .map(|&(name, weight, strength, place)| {
            let files = (face_files(VARIABLE_FONT)?.into_iter())
                .map(|file| FaceFile {
                    settings: vec![AxisSetting {
                        axis: AxisTag::WEIGHT,
                        value: weight,
                    }],
                    ..file
                })
                .collect();
            let faces = FamilyFaces {
                binding: FamilyBinding { strength, place },
                ..listed(files)
            };
            Ok((name, vec![faces]))
        })
        .collect::<Result<_, TestError>>()?;
    let source = ListedFaces {
        families,
        ..ListedFaces::default()
    };
    let registered = BTreeMap::from([(
        GenericFamily::SansSerif.name().to_owned(),
        read_faces(STATIC_FONTS)?,
    )]);
    let fonts = FontSet::new(registered, system_fonts(source));
    let requested: Vec<_> = tiers.iter().rev().map(|&(name, ..)| name).collect();
    let chain = fonts.fallback_chain(&requested).found;
    let bindings: Vec<_> = chain.iter().map(ChainedFamily::binding).collect();
    let tier_bindings =
        (tiers.iter()).map(|&(_, _, strength, place)| FamilyBinding { strength, place });
    let expected: Vec<_> = tier_bindings.chain([FamilyBinding::default()]).collect();
    assert_eq!(bindings, expected);
    Ok(())
}

#[test]
fn a_character_the_first_family_maps_reads_no_family_behind_it() -> Result<(), TestError> {
    let missing = |file: &str| {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(file);
        listed(vec![FaceFile::new(path, 0)])
    };
    let weakly_bound = FamilyFaces {
        binding: FamilyBinding {
            strength: BindingStrength::Weak,
            place: BindingPlace::InList,
        },
        ..missing("missing-weakly-bound.ttf")
    };
    let source = ListedFaces {
        families: BTreeMap::from([
            (
                "bound",
                vec![listed(face_files(VARIABLE_FONT)?), weakly_bound],
            ),
            (
                GenericFamily::SansSerif.name(),
                vec![missing("missing-default.ttf")],
            ),
        ]),
        ..ListedFaces::default()
    };
    let fonts = FontSet::new(BTreeMap::new(), system_fonts(source));
    let mapped = fonts.face_for('a', &["bound"], FaceStyle::default());
    assert!(mapped.found.is_some());
    assert_eq!(mapped.failures.len(), 0);
    let unmapped = fonts.face_for(NO_FONT_MAPS, &["bound"], FaceStyle::default());
    assert!(unmapped.found.is_none());
    assert_eq!(unmapped.failures.len(), 2);
    Ok(())
}

#[test]
fn a_failing_source_returns_its_failure_once_and_the_registered_family() -> Result<(), TestError> {
    let registered = BTreeMap::from([("probe".to_owned(), read_faces(STATIC_FONTS)?)]);
    let fonts = FontSet::new(registered, system_fonts(FailingSource));
    let fallback = fonts.fallback(&["missing", "probe"], FaceStyle::default());
    assert_eq!(fallback.found.len(), 1);
    assert!(matches!(
        fallback.failures.as_slice(),
        [
            FontSourceError::ListFamilyFaces { family: missing, cause: QueryFailure::Unavailable },
            FontSourceError::ListFamilyFaces { family: default, .. },
        ] if missing == "missing" && default == "sans-serif"
    ));
    let again = fonts.fallback(&["missing", "probe"], FaceStyle::default());
    assert_eq!((again.found.len(), again.failures.len()), (1, 0));
    Ok(())
}

#[test]
fn a_character_no_listed_family_maps_comes_from_the_faces_a_source_lists_for_it()
-> Result<(), TestError> {
    let source = Arc::new(ListedFaces {
        covering: face_files(VARIABLE_FONT)?,
        ..ListedFaces::default()
    });
    let mut store = Store::default();
    add_source(&mut store, Arc::clone(&source) as Arc<dyn FontSource>);
    let fonts = FontSet::new(BTreeMap::new(), SystemFonts::registered_in(&store));
    let style = weighing(FaceWeight::BOLD);
    let covering = fonts.face_for('a', &["missing"], style);
    assert_eq!(
        covering.found.map(|face| face.weight()),
        Some(FaceWeight::BOLD)
    );
    assert!(fonts.face_for('a', &["missing"], style).found.is_some());
    assert!(
        fonts
            .face_for(NO_FONT_MAPS, &["missing"], style)
            .found
            .is_none()
    );
    assert!(
        fonts
            .face_for(NO_FONT_MAPS, &["missing"], style)
            .found
            .is_none()
    );
    assert_eq!(source.fallback_queries.load(Ordering::Relaxed), 2);
    Ok(())
}

#[test]
fn a_listed_family_that_maps_the_character_answers_before_the_sources() -> Result<(), TestError> {
    let fonts = registered("probe", STATIC_FONTS)?;
    let listed = fonts.face_for('a', &["probe"], FaceStyle::default());
    let probe = fonts.family("probe").found;
    let first = probe.and_then(|family| family.instance(FaceStyle::default()));
    assert_eq!(
        listed.found.map(|face| face.id()),
        first.map(|face| face.id())
    );
    Ok(())
}

#[test]
fn a_registered_face_and_the_system_face_read_from_its_file_have_different_ids()
-> Result<(), TestError> {
    let files = face_files(STATIC_FONTS)?;
    let source = ListedFaces {
        families: BTreeMap::from([("listed", vec![listed(files)])]),
        ..ListedFaces::default()
    };
    let registered = BTreeMap::from([("probe".to_owned(), read_faces(STATIC_FONTS)?)]);
    let fonts = FontSet::new(registered, system_fonts(source));
    let first_id = |family: &str| {
        (fonts.family(family).found)
            .and_then(|family| family.instance(FaceStyle::default()))
            .map(|instance| instance.id())
    };
    let (probe, listed) = (first_id("probe"), first_id("listed"));
    assert!(probe.is_some() && listed.is_some());
    assert_ne!(probe, listed);
    assert_eq!(first_id("listed"), listed);
    Ok(())
}

#[test]
fn a_family_no_source_lists_is_absent_and_a_face_file_that_is_no_font_is_reported() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let source = ListedFaces {
        families: BTreeMap::from([("manifest", vec![listed(vec![FaceFile::new(manifest, 0)])])]),
        ..ListedFaces::default()
    };
    let fonts = FontSet::new(BTreeMap::new(), system_fonts(source));
    assert!(fonts.family("absent").found.is_none());
    let manifest = fonts.family("manifest");
    assert!(manifest.found.is_none());
    assert!(matches!(
        manifest.failures.as_slice(),
        [FontSourceError::ReadSystemFace {
            source: FontError::DecodeFaceFile { .. }
        }]
    ));
    assert!(matches!(
        FontFace::new(b"no font".to_vec(), 0),
        Err(FontError::DecodeFace { index: 0 })
    ));
}

#[test]
fn a_woff2_face_loads_as_an_sfnt_that_has_the_weight_axis() -> Result<(), TestError> {
    let face = FontFace::new(web_font("dm-sans-latin-wght-normal.woff2")?, 0)?;
    assert_eq!(face.data().get(..4), Some([0, 1, 0, 0].as_slice()));
    let fonts = FontSet::new(
        BTreeMap::from([("web".to_owned(), vec![face])]),
        SystemFonts::default(),
    );
    assert_eq!(
        instance_weight(&fonts, "web", FaceWeight::BOLD),
        Some(FaceWeight::BOLD)
    );
    Ok(())
}

#[test]
fn a_woff_face_loads_as_the_sfnt_it_wraps() -> Result<(), TestError> {
    let sfnt = std::fs::read(&font_paths(VARIABLE_FONT)?[0])?;
    let face = FontFace::new(woff_of(&sfnt)?, 0)?;
    assert_eq!(face.data().get(..6), sfnt.get(..6));
    Ok(())
}

#[test]
fn a_truncated_woff2_face_does_not_decompress() -> Result<(), TestError> {
    let mut woff2 = web_font("dm-sans-latin-wght-normal.woff2")?;
    woff2.truncate(woff2.len() / 2);
    assert!(matches!(
        FontFace::new(woff2, 0),
        Err(FontError::DecompressWebFont {
            format: WebFontFormat::Woff2
        })
    ));
    Ok(())
}

#[test]
fn generic_families_read_back_from_their_names() {
    assert_eq!(
        "sans-serif".parse::<GenericFamily>(),
        Ok(GenericFamily::SansSerif)
    );
    assert_eq!(
        "Sans Serif".parse::<GenericFamily>(),
        Err(UnknownGenericFamily)
    );
}

#[test]
fn a_face_listed_in_memory_loads_and_equal_bytes_listed_twice_share_one_id() -> Result<(), TestError>
{
    let bytes = std::fs::read(&font_paths(VARIABLE_FONT)?[0])?;
    let in_memory = || {
        listed(vec![FaceFile::in_memory(
            FaceBytes::new(bytes.as_slice()),
            0,
        )])
    };
    let source = ListedFaces {
        families: BTreeMap::from([
            ("first", vec![in_memory()]),
            ("second", vec![in_memory()]),
            ("file", vec![listed(face_files(VARIABLE_FONT)?)]),
        ]),
        ..ListedFaces::default()
    };
    let fonts = FontSet::new(BTreeMap::new(), system_fonts(source));
    let first_id = |family: &str| {
        (fonts.family(family).found)
            .and_then(|family| family.instance(FaceStyle::default()))
            .map(|instance| instance.id())
    };
    let (first, second, file) = (first_id("first"), first_id("second"), first_id("file"));
    assert!(first.is_some() && file.is_some());
    assert_eq!(first, second);
    assert_ne!(first, file);
    Ok(())
}

#[test]
fn a_face_that_is_no_font_is_reported_as_the_font_file_or_the_font_in_memory_it_lies_in() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let no_font = FaceFile::in_memory(FaceBytes::new(b"no font".as_slice()), 0);
    let source = ListedFaces {
        families: BTreeMap::from([
            ("no font", vec![listed(vec![no_font])]),
            (
                "manifest",
                vec![listed(vec![FaceFile::new(manifest.clone(), 0)])],
            ),
        ]),
        ..ListedFaces::default()
    };
    let fonts = FontSet::new(BTreeMap::new(), system_fonts(source));
    let reported = |family: &str| -> Vec<String> {
        let lookup = fonts.family(family);
        assert!(lookup.found.is_none());
        (lookup.failures.iter())
            .map(|failure| match failure {
                FontSourceError::ReadSystemFace { source } => source.to_string(),
                other => other.to_string(),
            })
            .collect()
    };
    assert_eq!(
        reported("no font"),
        ["the font of 7 bytes in memory (face 0) does not contain a font face"]
    );
    assert_eq!(
        reported("manifest"),
        [format!(
            "the font file {} (face 0) does not contain a font face",
            manifest.display()
        )]
    );
}
