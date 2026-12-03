// SPDX-License-Identifier: GPL-3.0-only
use super::{CrateKind, CrateRole, PackageMetadata};
use serde::Deserialize;

#[derive(Deserialize)]
struct Manifest {
    package: Package,
}

#[derive(Deserialize)]
struct Package {
    #[serde(default)]
    metadata: PackageMetadata,
}

fn metadata_of(manifest: &str) -> Result<PackageMetadata, toml::de::Error> {
    Ok(toml::from_str::<Manifest>(manifest)?.package.metadata)
}

#[test]
fn a_package_without_lavashell_metadata_has_no_kind_and_no_role() -> Result<(), toml::de::Error> {
    let metadata = metadata_of("[package]\nname = \"plain\"\n")?;
    assert_eq!((metadata.kind(), metadata.role()), (None, None));
    assert!(!metadata.is_test());
    Ok(())
}

#[test]
fn the_role_and_the_kind_are_read_from_the_lavashell_table() -> Result<(), toml::de::Error> {
    let test = metadata_of("[package.metadata.lavashell]\nrole = \"test\"\n")?;
    let library = metadata_of("[package.metadata.lavashell]\nrole = \"public-library\"\n")?;
    let program = metadata_of("[package.metadata.lavashell]\nkind = \"program\"\n")?;
    assert_eq!(test.role(), Some(CrateRole::Test));
    assert!(test.is_test());
    assert_eq!(library.role(), Some(CrateRole::PublicLibrary));
    assert_eq!(program.kind(), Some(CrateKind::Program));
    Ok(())
}

#[test]
fn an_unknown_role_or_key_fails_to_read() {
    assert!(metadata_of("[package.metadata.lavashell]\nrole = \"helper\"\n").is_err());
    assert!(metadata_of("[package.metadata.lavashell]\nscope = \"test\"\n").is_err());
}
