// SPDX-License-Identifier: GPL-3.0-only
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::{fmt, fs, io, iter};

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};

use crate::{BuildScriptError, manifest_directory, output_directory, rerun_if_changed, write_code};

mod target_cfg;
#[cfg(test)]
mod test_configuration;

pub use target_cfg::TargetCfgError;
use target_cfg::{BuildConfiguration, CargoBuildConfiguration, CfgPredicate};

#[derive(Debug, thiserror::Error)]
pub enum RegistrationError {
    #[error(transparent)]
    Script(#[from] BuildScriptError),
    #[error("cannot read {}; make the file readable", .manifest.display())]
    ReadManifest {
        manifest: PathBuf,
        source: io::Error,
    },
    #[error("cannot parse {}; fix the TOML error that follows", .manifest.display())]
    ParseManifest {
        manifest: PathBuf,
        source: toml::de::Error,
    },
    #[error(
        "no Cargo.toml above {} has a [workspace] table; build the crate from inside its workspace",
        .0.display()
    )]
    WorkspaceNotFound(PathBuf),
    #[error(
        "{} takes {dependency} from the workspace, but [workspace.dependencies] in {} has no \
         {dependency}; add {dependency} there",
        .dependent_manifest.display(),
        .workspace_manifest.display()
    )]
    WorkspaceEntryMissing {
        dependent_manifest: PathBuf,
        dependency: String,
        workspace_manifest: PathBuf,
    },
    #[error("{}", MissingRegistrations(.missing))]
    RegistrationMissing { missing: Vec<MissingRegistration> },
    #[error(
        "{child} registers with {parent}, but {} does not list {parent} for every target it lists \
         {child} for, so nothing runs what {child} registers there. List {parent} for those \
         targets too",
        .manifest.display()
    )]
    ParentNotListed {
        child: String,
        parent: String,
        manifest: PathBuf,
    },
    #[error(
        "{} lists {dependency} for the target {target}, so the build cannot tell on which \
         targets to register it. List it under a cfg(..) target made of any, all, not, names and \
         name = \"value\" pairs instead",
        .manifest.display()
    )]
    TargetCfg {
        manifest: PathBuf,
        dependency: String,
        target: String,
        source: TargetCfgError,
    },
}

#[derive(Debug)]
pub struct MissingRegistration {
    dependent: String,
    extended: String,
    register_file: PathBuf,
}

struct MissingRegistrations<'a>(&'a [MissingRegistration]);

#[derive(Deserialize)]
struct DependencyTable {
    #[serde(default)]
    dependencies: BTreeMap<String, DependencyRequest>,
}

const STORE_CRATE: &str = "lavashell-store";

#[derive(Deserialize)]
struct Manifest {
    #[serde(flatten)]
    own: DependencyTable,
    #[serde(default)]
    target: BTreeMap<String, DependencyTable>,
    #[serde(default)]
    features: BTreeMap<String, Vec<FeatureEntry>>,
}

// https://doc.rust-lang.org/cargo/reference/features.html#dependency-features
#[derive(Deserialize)]
#[serde(from = "String")]
enum FeatureEntry {
    Dependency(String),
    DependencyFeature(String),
    WeakDependencyFeature,
    Feature,
}

#[derive(Deserialize)]
struct WorkspaceManifest {
    workspace: Option<DependencyTable>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum DependencyRequest {
    Detailed {
        path: Option<PathBuf>,
        #[serde(default)]
        workspace: bool,
        #[serde(default)]
        optional: bool,
    },
    Version(IgnoredAny),
}

struct Workspace {
    directory: PathBuf,
    dependencies: BTreeMap<String, DependencyRequest>,
}

struct LocalCrate {
    name: String,
    directory: PathBuf,
    optional: bool,
}

enum RegisterFile {
    Present,
    Absent { path: PathBuf },
}

enum Listing {
    Everywhere,
    Targets(Vec<CfgPredicate>),
}

struct RegisteringCrate {
    name: String,
    enabling_features: Option<BTreeSet<String>>,
    listing: Listing,
}

#[derive(Default)]
struct Inputs(BTreeSet<PathBuf>);

struct Registrations {
    registering_crates: Vec<RegisteringCrate>,
    inputs: Inputs,
}

pub fn generate_registrations() -> Result<(), RegistrationError> {
    let registrations = Registrations::find(&manifest_directory()?)?;
    registrations
        .inputs
        .0
        .iter()
        .try_for_each(|input| rerun_if_changed(input))?;
    Ok(write_code(
        output_directory()?.join("registrations.rs"),
        registrations.register_all(&CargoBuildConfiguration),
    )?)
}

impl Registrations {
    fn find(crate_directory: &Path) -> Result<Self, RegistrationError> {
        let mut inputs = Inputs::default();
        let workspace = Workspace::find_above(crate_directory, &mut inputs)?;
        let manifest: Manifest = inputs.read_manifest(&manifest_of(crate_directory))?;
        let listed = workspace.local_crates(crate_directory, &manifest)?;
        let mut registering_crates = Vec::new();
        let mut missing = Vec::new();
        for dependency in &listed {
            let register_file = inputs.probe_register_file(&dependency.directory);
            let parents = workspace.local_dependencies(&dependency.directory, &mut inputs)?;
            let extended = (parents.iter())
                .filter(|parent| dependency.extends(parent))
                .max_by_key(|parent| parent.name.len());
            let uses_the_store = (parents.iter()).any(|parent| parent.name == STORE_CRATE);
            match (register_file, extended) {
                (RegisterFile::Present, Some(parent))
                    if !manifest.lists_wherever(&parent.name, &dependency.name) =>
                {
                    return Err(RegistrationError::ParentNotListed {
                        child: dependency.name.clone(),
                        parent: parent.name.clone(),
                        manifest: manifest_of(crate_directory),
                    });
                }
                (RegisterFile::Present, _) => registering_crates.push(RegisteringCrate {
                    name: dependency.name.clone(),
                    enabling_features: (dependency.optional)
                        .then(|| manifest.features_enabling(&dependency.name)),
                    listing: manifest
                        .listing_of(&dependency.name, &manifest_of(crate_directory))?,
                }),
                (RegisterFile::Absent { path }, Some(extended)) if uses_the_store => {
                    missing.push(MissingRegistration {
                        dependent: dependency.name.clone(),
                        extended: extended.name.clone(),
                        register_file: path,
                    });
                }
                (RegisterFile::Absent { .. }, _) => {}
            }
        }
        if !missing.is_empty() {
            return Err(RegistrationError::RegistrationMissing { missing });
        }
        Ok(Self {
            registering_crates,
            inputs,
        })
    }

    fn register_all(&self, built: &impl BuildConfiguration) -> TokenStream {
        let calls = (self.registering_crates.iter())
            .filter(|registering| registering.is_built(built))
            .map(|registering| {
                let name = format_ident!("{}", registering.name.replace('-', "_"));
                quote! { #name::register::register(store); }
            });
        let store_crate = format_ident!("{}", STORE_CRATE.replace('-', "_"));
        quote! {
            fn register_all(store: &mut #store_crate::Store) {
                #(#calls)*
            }
        }
    }
}

impl Workspace {
    fn find_above(crate_directory: &Path, inputs: &mut Inputs) -> Result<Self, RegistrationError> {
        for directory in crate_directory.ancestors().skip(1) {
            let manifest = manifest_of(directory);
            if !manifest.is_file() {
                continue;
            }
            let candidate: WorkspaceManifest = inputs.read_manifest(&manifest)?;
            if let Some(workspace) = candidate.workspace {
                return Ok(Self {
                    directory: directory.to_owned(),
                    dependencies: workspace.dependencies,
                });
            }
        }
        Err(RegistrationError::WorkspaceNotFound(
            crate_directory.to_owned(),
        ))
    }

    fn local_dependencies(
        &self,
        dependent_directory: &Path,
        inputs: &mut Inputs,
    ) -> Result<Vec<LocalCrate>, RegistrationError> {
        let manifest: Manifest = inputs.read_manifest(&manifest_of(dependent_directory))?;
        self.local_crates(dependent_directory, &manifest)
    }

    fn local_crates(
        &self,
        dependent_directory: &Path,
        manifest: &Manifest,
    ) -> Result<Vec<LocalCrate>, RegistrationError> {
        let mut local = Vec::new();
        for (name, request) in manifest.dependencies() {
            if let Some(directory) = self.locate(dependent_directory, name, request)? {
                local.push(LocalCrate {
                    name: name.to_owned(),
                    directory,
                    optional: request.is_optional(),
                });
            }
        }
        Ok(local)
    }

    fn locate(
        &self,
        dependent_directory: &Path,
        name: &str,
        request: &DependencyRequest,
    ) -> Result<Option<PathBuf>, RegistrationError> {
        match request {
            DependencyRequest::Detailed {
                workspace: true, ..
            } => {
                let entry = self.dependencies.get(name).ok_or_else(|| {
                    RegistrationError::WorkspaceEntryMissing {
                        dependent_manifest: manifest_of(dependent_directory),
                        dependency: name.to_owned(),
                        workspace_manifest: manifest_of(&self.directory),
                    }
                })?;
                Ok(entry.path().map(|path| self.directory.join(path)))
            }
            _ => Ok(request.path().map(|path| dependent_directory.join(path))),
        }
    }
}

impl RegisteringCrate {
    // https://doc.rust-lang.org/cargo/reference/features.html#optional-dependencies
    fn is_built(&self, built: &impl BuildConfiguration) -> bool {
        let enabled = built.values("feature").unwrap_or_default();
        let feature_enabled = (self.enabling_features.as_ref())
            .is_none_or(|features| features.iter().any(|feature| enabled.contains(feature)));
        feature_enabled && self.listing.holds(built)
    }
}

impl Listing {
    fn holds(&self, built: &impl BuildConfiguration) -> bool {
        match self {
            Self::Everywhere => true,
            Self::Targets(targets) => targets.iter().any(|target| target.holds(built)),
        }
    }
}

impl DependencyTable {
    fn lists(&self, dependency: &str) -> bool {
        self.dependencies.contains_key(dependency)
    }
}

impl Manifest {
    fn tables(&self) -> impl Iterator<Item = &DependencyTable> {
        iter::once(&self.own).chain(self.target.values())
    }

    fn dependencies(&self) -> BTreeMap<&str, &DependencyRequest> {
        (self.tables())
            .flat_map(|table| table.dependencies.iter())
            .map(|(name, request)| (name.as_str(), request))
            .collect()
    }

    // https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#platform-specific-dependencies
    fn listing_of(&self, dependency: &str, manifest: &Path) -> Result<Listing, RegistrationError> {
        match self.targets_listing(dependency) {
            None => Ok(Listing::Everywhere),
            Some(targets) => (targets.into_iter())
                .map(|target| {
                    CfgPredicate::of_target(target).map_err(|source| RegistrationError::TargetCfg {
                        manifest: manifest.to_owned(),
                        dependency: dependency.to_owned(),
                        target: target.to_owned(),
                        source,
                    })
                })
                .collect::<Result<_, _>>()
                .map(Listing::Targets),
        }
    }

    fn targets_listing(&self, dependency: &str) -> Option<BTreeSet<&str>> {
        (!self.own.lists(dependency)).then(|| {
            (self.target.iter())
                .filter(|(_, table)| table.lists(dependency))
                .map(|(target, _)| target.as_str())
                .collect()
        })
    }

    fn lists_wherever(&self, parent: &str, child: &str) -> bool {
        match (self.targets_listing(parent), self.targets_listing(child)) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(parent), Some(child)) => child.is_subset(&parent),
        }
    }

    // https://doc.rust-lang.org/cargo/reference/features.html#optional-dependencies
    fn features_enabling(&self, dependency: &str) -> BTreeSet<String> {
        let enabled_explicitly = (self.features.values().flatten())
            .any(|entry| matches!(entry, FeatureEntry::Dependency(name) if name == dependency));
        let implicit = (!enabled_explicitly).then(|| dependency.to_owned());
        (self.features.iter())
            .filter(|(_, entries)| entries.iter().any(|entry| entry.enables(dependency)))
            .map(|(feature, _)| feature.clone())
            .chain(implicit)
            .collect()
    }
}

impl From<String> for FeatureEntry {
    fn from(entry: String) -> Self {
        if let Some(dependency) = entry.strip_prefix("dep:") {
            return Self::Dependency(dependency.to_owned());
        }
        match entry
            .split_once('/')
            .map(|(dependency, _feature)| dependency)
        {
            Some(dependency) if dependency.ends_with('?') => Self::WeakDependencyFeature,
            Some(dependency) => Self::DependencyFeature(dependency.to_owned()),
            None => Self::Feature,
        }
    }
}

impl FeatureEntry {
    fn enables(&self, dependency: &str) -> bool {
        matches!(self, Self::Dependency(name) | Self::DependencyFeature(name) if name == dependency)
    }
}

impl DependencyRequest {
    fn path(&self) -> Option<&Path> {
        match self {
            Self::Detailed { path, .. } => path.as_deref(),
            Self::Version(_) => None,
        }
    }

    fn is_optional(&self) -> bool {
        matches!(self, Self::Detailed { optional: true, .. })
    }
}

impl LocalCrate {
    fn extends(&self, parent: &LocalCrate) -> bool {
        (self.name.strip_prefix(&parent.name)).is_some_and(|suffix| suffix.starts_with('-'))
    }
}

impl Inputs {
    // https://doc.rust-lang.org/cargo/reference/build-scripts.html#rerun-if-changed
    fn probe_register_file(&mut self, crate_directory: &Path) -> RegisterFile {
        let source_directory = crate_directory.join("src");
        let path = source_directory.join("register.rs");
        if path.is_file() {
            self.0.extend([path]);
            RegisterFile::Present
        } else {
            self.0.extend([source_directory]);
            RegisterFile::Absent { path }
        }
    }

    fn read_manifest<T: DeserializeOwned>(
        &mut self,
        manifest: &Path,
    ) -> Result<T, RegistrationError> {
        self.0.extend([manifest.to_owned()]);
        let text =
            fs::read_to_string(manifest).map_err(|source| RegistrationError::ReadManifest {
                manifest: manifest.to_owned(),
                source,
            })?;
        toml::from_str(&text).map_err(|source| RegistrationError::ParseManifest {
            manifest: manifest.to_owned(),
            source,
        })
    }
}

fn manifest_of(crate_directory: &Path) -> PathBuf {
    crate_directory.join("Cargo.toml")
}

impl fmt::Display for MissingRegistration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{dependent} uses {extended} and its name starts with `{extended}-`, so {dependent} \
             has to register with {extended}; add {} with `pub fn register(store: &mut Store)`",
            self.register_file.display(),
            dependent = self.dependent,
            extended = self.extended,
        )
    }
}

impl fmt::Display for MissingRegistrations<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, missing) in self.0.iter().enumerate() {
            if index > 0 {
                formatter.write_str("; ")?;
            }
            write!(formatter, "{missing}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
