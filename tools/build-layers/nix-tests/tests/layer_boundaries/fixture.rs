// SPDX-License-Identifier: GPL-3.0-only
use crate::manifests::{Dependency, MemberManifest, WorkspaceManifest};
use lavashell_cargo_model::lock::{CargoLock, LockReference, LockedPackage};
use lavashell_enum_values::enum_with_values;
use lavashell_nix_tests::evaluation::evaluate;
use lavashell_nix_tests::fixture_error::FixtureError;
use lavashell_nix_tests::repository::{copy_repository, projection_contract};
use lavashell_nix_tests::toml_files::{edit_toml, read_toml};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use tempfile::TempDir;

const EXPRESSION: &str = "layer-derivations.nix";
const STALE_EXPRESSION: &str = "stale-layer-derivations.nix";

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum LayerDerivation {
        Registry,
        Framework,
        Engine,
        Unified,
        ReferenceFramework,
        Reference,
        Native,
    }

    const ALL;
}

impl LayerDerivation {
    fn is_on_engine(self) -> bool {
        match self {
            Self::Engine | Self::Unified | Self::ReferenceFramework | Self::Reference => true,
            Self::Registry | Self::Framework | Self::Native => false,
        }
    }

    fn is_on_shared_framework(self) -> bool {
        match self {
            Self::Framework | Self::ReferenceFramework | Self::Reference | Self::Native => true,
            Self::Registry | Self::Engine | Self::Unified => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Derivation {
    Layer(LayerDerivation),
    OfPackagedCrate(String),
}

impl Derivation {
    pub fn layers_on_engine() -> Vec<Self> {
        (LayerDerivation::ALL.into_iter())
            .filter(|layer| layer.is_on_engine())
            .map(Self::Layer)
            .collect()
    }
}

#[derive(Deserialize)]
pub struct CrateWithEngine {
    pub engine: Derivation,
    pub unified: Derivation,
    pub framework: Derivation,
    pub package: Derivation,
}

impl CrateWithEngine {
    fn built_on_framework(&self) -> [&Derivation; 2] {
        [&self.framework, &self.package]
    }
}

struct DerivationsOfPackage<'route> {
    package: &'route Derivation,
    on_shared_framework: bool,
    derivations: Vec<&'route Derivation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackagesByRoute {
    pub registry_only: Vec<Derivation>,
    pub framework_with_engine: Vec<CrateWithEngine>,
}

impl PackagesByRoute {
    fn dependency_layers(&self) -> impl Iterator<Item = &Derivation> {
        self.framework_with_engine
            .iter()
            .flat_map(|with_engine| [&with_engine.engine, &with_engine.unified])
    }

    fn derivations_of_packages(&self) -> impl Iterator<Item = DerivationsOfPackage<'_>> {
        let registry_only = self
            .registry_only
            .iter()
            .map(|package| DerivationsOfPackage {
                package,
                on_shared_framework: false,
                derivations: vec![package],
            });
        let with_engine =
            self.framework_with_engine
                .iter()
                .map(|with_engine| DerivationsOfPackage {
                    package: &with_engine.package,
                    on_shared_framework: true,
                    derivations: with_engine.built_on_framework().to_vec(),
                });
        registry_only.chain(with_engine)
    }

    pub fn crate_with_engine(&self, name: &str) -> Result<&CrateWithEngine, LayerTestError> {
        self.framework_with_engine
            .iter()
            .find(|with_engine| is_package_named(&with_engine.package, name))
            .ok_or_else(|| LayerTestError::MissingCrateWithEngine {
                name: name.to_owned(),
            })
    }
}

fn is_package_named(package: &Derivation, name: &str) -> bool {
    matches!(package, Derivation::OfPackagedCrate(packaged) if packaged == name)
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Variant {
    Plain,
    GuiTools,
}

enum_with_values! {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    enum TreeKey {
        Directory,
        PackagesByRoute,
    }

    const ALL;
}

#[derive(Serialize)]
struct DerivationArguments<'arguments, Key> {
    root: &'arguments Path,
    variant: Variant,
    keys: &'arguments [Key],
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tree {
    directory: PathBuf,
    packages_by_route: PackagesByRoute,
}

#[derive(Default)]
pub struct BuildsByDependency {
    pub depending: Vec<Derivation>,
    pub independent: Vec<Derivation>,
}

pub type Layers = BTreeMap<Derivation, String>;

#[derive(Debug, thiserror::Error)]
pub enum LayerTestError {
    #[error(transparent)]
    Fixture(#[from] FixtureError),
    #[error("the unedited repository cannot be evaluated: {0}")]
    Base(Arc<LayerTestError>),
    #[error("the reference directory {directory} is outside the repository")]
    ReferenceOutside { directory: PathBuf },
    #[error("{name} is not a packaged crate on the route with an engine layer")]
    MissingCrateWithEngine { name: String },
    #[error("the packaged crates do not build the crate {name}")]
    NoPackageBuildsCrate { name: String },
    #[error("the projection contract does not list the packaged crate {package:?}")]
    MissingFromContract { package: Derivation },
    #[error("{version} does not end in a patch number")]
    UnbumpableVersion { version: String },
    #[error("the workspace has no dependency {name} with a version")]
    MissingDependency { name: String },
    #[error("the lock contains {count} packages {name} {version}")]
    LockedPackageCount {
        name: String,
        version: String,
        count: usize,
    },
}

impl From<std::io::Error> for LayerTestError {
    fn from(error: std::io::Error) -> Self {
        Self::Fixture(FixtureError::from(error))
    }
}

pub struct Base {
    pub layers: Layers,
    pub reference: PathBuf,
    pub packages: PackagesByRoute,
    crates_by_package: BTreeMap<Derivation, BTreeSet<String>>,
    native_crates: BTreeSet<String>,
}

impl Base {
    fn crates_of(&self, package: &Derivation) -> Result<&BTreeSet<String>, LayerTestError> {
        self.crates_by_package
            .get(package)
            .ok_or_else(|| LayerTestError::MissingFromContract {
                package: package.clone(),
            })
    }

    pub fn split_builds_by_dependency_on(
        &self,
        crate_name: &str,
    ) -> Result<BuildsByDependency, LayerTestError> {
        let mut by_dependency = BuildsByDependency::default();
        let in_shared_framework = self.native_crates.contains(crate_name);
        for DerivationsOfPackage {
            package,
            on_shared_framework,
            derivations,
        } in self.packages.derivations_of_packages()
        {
            let side = if (in_shared_framework && on_shared_framework)
                || self.crates_of(package)?.contains(crate_name)
            {
                &mut by_dependency.depending
            } else {
                &mut by_dependency.independent
            };
            side.extend(derivations.into_iter().cloned());
        }
        if in_shared_framework {
            by_dependency.depending.extend(
                (LayerDerivation::ALL.into_iter())
                    .filter(|layer| layer.is_on_shared_framework())
                    .map(Derivation::Layer),
            );
        }
        if by_dependency.depending.is_empty() {
            return Err(LayerTestError::NoPackageBuildsCrate {
                name: crate_name.to_owned(),
            });
        }
        Ok(by_dependency)
    }

    pub fn packages_built_of_native_crates(&self) -> Result<Vec<Derivation>, LayerTestError> {
        let mut built_of_native = Vec::new();
        for DerivationsOfPackage {
            package,
            derivations,
            ..
        } in self.packages.derivations_of_packages()
        {
            if self.crates_of(package)?.is_subset(&self.native_crates) {
                built_of_native.extend(derivations.into_iter().cloned());
            }
        }
        Ok(built_of_native)
    }

    pub fn all(&self) -> Vec<Derivation> {
        self.all_except(&[])
    }

    pub fn all_except(&self, excluded: &[Derivation]) -> Vec<Derivation> {
        self.layers
            .keys()
            .filter(|layer| !excluded.contains(layer))
            .cloned()
            .collect()
    }

    fn layer_of_every_crate_with_engine(
        &self,
        layer: LayerDerivation,
        of: fn(&CrateWithEngine) -> &Derivation,
    ) -> Vec<Derivation> {
        std::iter::once(Derivation::Layer(layer))
            .chain(self.packages.framework_with_engine.iter().map(of).cloned())
            .collect()
    }

    pub fn engines(&self) -> Vec<Derivation> {
        self.layer_of_every_crate_with_engine(LayerDerivation::Engine, |with_engine| {
            &with_engine.engine
        })
    }

    pub fn unified_layers(&self) -> Vec<Derivation> {
        self.layer_of_every_crate_with_engine(LayerDerivation::Unified, |with_engine| {
            &with_engine.unified
        })
    }
}

pub struct Fixture(TempDir);

impl Fixture {
    pub fn new() -> Result<Self, FixtureError> {
        let directory = tempfile::tempdir()?;
        copy_repository(&directory.path().join("repository"))?;
        Ok(Self(directory))
    }

    pub fn root(&self) -> PathBuf {
        self.0.path().join("repository")
    }

    fn evaluate_keys<Value: DeserializeOwned>(
        &self,
        expression: &str,
        variant: Variant,
        keys: &[impl Serialize],
    ) -> Result<Value, FixtureError> {
        evaluate(
            expression,
            &DerivationArguments {
                root: &self.root(),
                variant,
                keys,
            },
        )
    }

    pub fn layers(&self, variant: Variant, keys: &[Derivation]) -> Result<Layers, FixtureError> {
        self.evaluate_keys(EXPRESSION, variant, keys)
    }

    pub fn all_layers(&self) -> Result<Layers, LayerTestError> {
        Ok(self.layers(Variant::Plain, &base()?.all())?)
    }

    fn tree(&self) -> Result<Tree, FixtureError> {
        self.evaluate_keys(EXPRESSION, Variant::Plain, &TreeKey::ALL)
    }

    pub fn stale_layers(&self) -> Result<Vec<Derivation>, LayerTestError> {
        let mut stale: Vec<Derivation> =
            self.evaluate_keys(STALE_EXPRESSION, Variant::Plain, &base()?.all())?;
        stale.sort();
        Ok(stale)
    }

    pub fn edit_lock(
        &self,
        edit: impl FnOnce(&mut CargoLock) -> Result<(), LayerTestError>,
    ) -> Result<(), LayerTestError> {
        edit_toml(&self.root().join("Cargo.lock"), edit)
    }

    pub fn edit_workspace(
        &self,
        edit: impl FnOnce(&mut WorkspaceManifest) -> Result<(), LayerTestError>,
    ) -> Result<(), LayerTestError> {
        edit_toml(&self.root().join("Cargo.toml"), edit)
    }

    pub fn edit_member(
        &self,
        member: &Path,
        edit: impl FnOnce(&mut MemberManifest) -> Result<(), LayerTestError>,
    ) -> Result<(), LayerTestError> {
        edit_toml(&self.root().join(member).join("Cargo.toml"), edit)
    }

    pub fn bump_workspace_dependency(&self, name: &str) -> Result<(), LayerTestError> {
        let mut old = String::new();
        self.edit_workspace(|manifest| {
            let version = manifest
                .workspace
                .dependencies
                .get_mut(name)
                .and_then(Dependency::version_mut)
                .ok_or_else(|| LayerTestError::MissingDependency {
                    name: name.to_owned(),
                })?;
            version.trim_start_matches('=').clone_into(&mut old);
            *version = format!("={}", bumped(&old)?);
            Ok(())
        })?;
        self.edit_lock(|lock| bump_locked_package(lock, name, &old, &bumped(&old)?))
    }
}

fn evaluate_base() -> Result<Base, LayerTestError> {
    let fixture = Fixture::new()?;
    let tree = fixture.tree()?;
    let reference = tree
        .directory
        .strip_prefix(fixture.root())
        .map(Path::to_owned)
        .map_err(|_outside| LayerTestError::ReferenceOutside {
            directory: tree.directory.clone(),
        })?;
    let packages = tree.packages_by_route;
    let all: Vec<_> = (LayerDerivation::ALL.into_iter())
        .map(Derivation::Layer)
        .chain(packages.dependency_layers().cloned())
        .chain(
            packages
                .derivations_of_packages()
                .flat_map(|of_package| of_package.derivations)
                .cloned(),
        )
        .collect();
    Ok(Base {
        layers: fixture.layers(Variant::Plain, &all)?,
        reference,
        packages,
        crates_by_package: read_crates_by_package(&fixture.root())?,
        native_crates: read_native_crates(&fixture.root())?,
    })
}

fn crates_built_by_member(
    root: &Path,
    lock: &CargoLock,
    directory: &str,
) -> Result<BTreeSet<String>, LayerTestError> {
    let manifest: MemberManifest = read_toml(&root.join(directory).join("Cargo.toml"))?;
    Ok(crates_built_by(lock, &manifest.package.name))
}

fn read_crates_by_package(
    root: &Path,
) -> Result<BTreeMap<Derivation, BTreeSet<String>>, LayerTestError> {
    let lock: CargoLock = read_toml(&root.join("Cargo.lock"))?;
    projection_contract()?
        .packaged_crates
        .into_iter()
        .map(|(package, directory)| {
            Ok((
                Derivation::OfPackagedCrate(package),
                crates_built_by_member(root, &lock, &directory)?,
            ))
        })
        .collect()
}

fn read_native_crates(root: &Path) -> Result<BTreeSet<String>, LayerTestError> {
    let lock: CargoLock = read_toml(&root.join("Cargo.lock"))?;
    crates_built_by_member(root, &lock, &projection_contract()?.native_directory)
}

fn crates_built_by(lock: &CargoLock, package: &str) -> BTreeSet<String> {
    let mut by_name: BTreeMap<&str, Vec<&LockedPackage>> = BTreeMap::new();
    for locked in &lock.package {
        by_name.entry(&locked.name).or_default().push(locked);
    }
    let resolve = |reference: &LockReference| -> Vec<&LockedPackage> {
        let LockReference::Read(id) = reference else {
            return Vec::new();
        };
        by_name
            .get(id.name.as_str())
            .map_or_else(Vec::new, |candidates| {
                candidates
                    .iter()
                    .filter(|locked| {
                        id.version
                            .as_ref()
                            .is_none_or(|version| *version == locked.version)
                    })
                    .copied()
                    .collect()
            })
    };
    let mut reached: BTreeSet<(&str, &str)> = BTreeSet::new();
    let mut pending: Vec<&LockedPackage> = lock
        .local_packages()
        .filter(|locked| locked.name == package)
        .collect();
    while let Some(locked) = pending.pop() {
        if reached.insert((&locked.name, &locked.version)) {
            pending.extend(locked.dependencies.iter().flat_map(resolve));
        }
    }
    reached
        .into_iter()
        .map(|(name, _)| name.to_owned())
        .collect()
}

pub fn base() -> Result<&'static Base, LayerTestError> {
    static BASE: OnceLock<Result<Base, Arc<LayerTestError>>> = OnceLock::new();
    BASE.get_or_init(|| evaluate_base().map_err(Arc::new))
        .as_ref()
        .map_err(|error| LayerTestError::Base(Arc::clone(error)))
}

pub fn bumped(version: &str) -> Result<String, LayerTestError> {
    let unbumpable = || LayerTestError::UnbumpableVersion {
        version: version.to_owned(),
    };
    let (leading, patch) = version.rsplit_once('.').ok_or_else(unbumpable)?;
    let patch: u64 = patch.parse().map_err(|_not_a_number| unbumpable())?;
    Ok(format!("{leading}.{}", patch + 1))
}

pub fn bump_locked_package(
    lock: &mut CargoLock,
    name: &str,
    old: &str,
    new: &str,
) -> Result<(), LayerTestError> {
    let mut matching: Vec<_> = lock
        .package
        .iter_mut()
        .filter(|package| package.name == name && package.version == old)
        .collect();
    match matching.as_mut_slice() {
        [package] => {
            new.clone_into(&mut package.version);
            Ok(())
        }
        others => Err(LayerTestError::LockedPackageCount {
            name: name.to_owned(),
            version: old.to_owned(),
            count: others.len(),
        }),
    }
}
