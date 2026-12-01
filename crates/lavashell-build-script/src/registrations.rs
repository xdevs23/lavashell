// SPDX-License-Identifier: GPL-3.0-only
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::{fmt, fs, io, iter};

use lavashell_enum_values::enum_with_values;
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use quote::{format_ident, quote};
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};

use crate::{BuildScriptError, manifest_directory, output_directory, rerun_if_changed, write_code};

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
        "{} lists {dependency} for the target {target}, which is not a cfg(..) expression, so \
         the build cannot tell on which targets to register it. List it under a cfg(..) target \
         instead",
        .manifest.display()
    )]
    TargetWithoutCfg {
        manifest: PathBuf,
        dependency: String,
        target: String,
    },
    #[error(
        "{} lists {dependency} for the target {target}, whose cfg expression is not valid Rust. \
         Fix the expression",
        .manifest.display()
    )]
    ParseTargetCfg {
        manifest: PathBuf,
        dependency: String,
        target: String,
        source: proc_macro2::LexError,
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
    #[serde(default, rename = "dev-dependencies")]
    dev_dependencies: BTreeMap<String, DependencyRequest>,
}

const STORE_CRATE: &str = "lavashell-store";

// https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#development-dependencies
enum_with_values! {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DependencyKind {
        Normal,
        Development,
    }

    const ALL;
}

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

struct Listing {
    kind: DependencyKind,
    targets: Option<Vec<TokenStream>>,
}

struct RegisteringCrate {
    name: String,
    enabling_features: Option<BTreeSet<String>>,
    listings: Vec<Listing>,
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
        registrations.register_all(),
    )?)
}

impl Registrations {
    fn find(crate_directory: &Path) -> Result<Self, RegistrationError> {
        let mut inputs = Inputs::default();
        let workspace = Workspace::find_above(crate_directory, &mut inputs)?;
        let manifest: Manifest = inputs.read_manifest(&manifest_of(crate_directory))?;
        let listed =
            workspace.local_crates(crate_directory, &manifest, DependencyKind::Development)?;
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
                    listings: manifest
                        .listings_of(&dependency.name, &manifest_of(crate_directory))?,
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

    fn register_all(&self) -> TokenStream {
        let calls = (self.registering_crates.iter()).map(|registering| {
            let name = format_ident!("{}", registering.name.replace('-', "_"));
            let feature_gate = (registering.enabling_features.as_ref())
                .map(|features| quote! { #[cfg(any(#(feature = #features),*))] });
            let listing_gate = match registering.listings.as_slice() {
                [only] => only.gates(),
                listings => {
                    let predicates = listings.iter().map(Listing::predicate);
                    quote! { #[cfg(any(#(#predicates),*))] }
                }
            };
            quote! { #feature_gate #listing_gate #name::register::register(store); }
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
        self.local_crates(dependent_directory, &manifest, DependencyKind::Normal)
    }

    fn local_crates(
        &self,
        dependent_directory: &Path,
        manifest: &Manifest,
        kind: DependencyKind,
    ) -> Result<Vec<LocalCrate>, RegistrationError> {
        let mut local = Vec::new();
        for (name, request) in manifest.dependencies(kind) {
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

impl Listing {
    fn targets_predicate(&self) -> TokenStream {
        (self.targets.as_ref())
            .map_or_else(|| quote! { all() }, |targets| quote! { any(#(#targets),*) })
    }

    fn predicate(&self) -> TokenStream {
        let targets = self.targets_predicate();
        match self.kind {
            DependencyKind::Normal => targets,
            DependencyKind::Development => quote! { all(test, #targets) },
        }
    }

    fn gates(&self) -> TokenStream {
        let test_gate = (self.kind == DependencyKind::Development).then(|| quote! { #[cfg(test)] });
        let targets = self.targets.as_ref();
        let target_gate = targets.map(|targets| quote! { #[cfg(any(#(#targets),*))] });
        quote! { #test_gate #target_gate }
    }
}

impl DependencyTable {
    fn lists_as(&self, dependency: &str, kind: DependencyKind) -> bool {
        match kind {
            DependencyKind::Normal => self.dependencies.contains_key(dependency),
            DependencyKind::Development => self.dev_dependencies.contains_key(dependency),
        }
    }

    fn listed(&self, kind: DependencyKind) -> impl Iterator<Item = (&String, &DependencyRequest)> {
        let development = (kind == DependencyKind::Development).then_some(&self.dev_dependencies);
        (self.dependencies.iter()).chain(development.into_iter().flatten())
    }

    fn lists(&self, dependency: &str, kind: DependencyKind) -> bool {
        self.listed(kind).any(|(name, _)| name == dependency)
    }
}

impl Manifest {
    fn tables(&self) -> impl Iterator<Item = &DependencyTable> {
        iter::once(&self.own).chain(self.target.values())
    }

    fn dependencies(&self, kind: DependencyKind) -> BTreeMap<&str, &DependencyRequest> {
        (self.tables())
            .flat_map(|table| table.listed(kind))
            .map(|(name, request)| (name.as_str(), request))
            .collect()
    }

    fn kind_of(&self, dependency: &str) -> DependencyKind {
        if (self.tables()).any(|table| table.lists(dependency, DependencyKind::Normal)) {
            DependencyKind::Normal
        } else {
            DependencyKind::Development
        }
    }

    // https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#platform-specific-dependencies
    fn listings_of(
        &self,
        dependency: &str,
        manifest: &Path,
    ) -> Result<Vec<Listing>, RegistrationError> {
        let listing = |kind| -> Option<Result<Listing, RegistrationError>> {
            let targets: Vec<&str> = (self.target.iter())
                .filter(|(_, table)| table.lists_as(dependency, kind))
                .map(|(target, _)| target.as_str())
                .collect();
            let everywhere = self.own.lists_as(dependency, kind);
            (everywhere || !targets.is_empty()).then(|| {
                let targets = (!everywhere)
                    .then(|| {
                        (targets.into_iter())
                            .map(|target| cfg_predicate(target, dependency, manifest))
                            .collect()
                    })
                    .transpose()?;
                Ok(Listing { kind, targets })
            })
        };
        let listings = (DependencyKind::ALL.into_iter())
            .filter_map(listing)
            .collect::<Result<Vec<_>, _>>()?;
        let listed_everywhere = (listings.iter())
            .find(|listing| listing.kind == DependencyKind::Normal && listing.targets.is_none());
        Ok(match listed_everywhere {
            Some(everywhere) => vec![Listing {
                kind: everywhere.kind,
                targets: None,
            }],
            None => listings,
        })
    }

    fn targets_listing(&self, dependency: &str, kind: DependencyKind) -> Option<BTreeSet<&str>> {
        (!self.own.lists(dependency, kind)).then(|| {
            (self.target.iter())
                .filter(|(_, table)| table.lists(dependency, kind))
                .map(|(target, _)| target.as_str())
                .collect()
        })
    }

    fn lists_wherever(&self, parent: &str, child: &str) -> bool {
        let kind = self.kind_of(child);
        match (
            self.targets_listing(parent, kind),
            self.targets_listing(child, kind),
        ) {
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

fn cfg_predicate(
    target: &str,
    dependency: &str,
    manifest: &Path,
) -> Result<TokenStream, RegistrationError> {
    let tokens: TokenStream =
        (target.parse()).map_err(|source| RegistrationError::ParseTargetCfg {
            manifest: manifest.to_owned(),
            dependency: dependency.to_owned(),
            target: target.to_owned(),
            source,
        })?;
    match tokens.into_iter().collect::<Vec<_>>().as_slice() {
        [TokenTree::Ident(cfg), TokenTree::Group(predicate)]
            if cfg == "cfg" && predicate.delimiter() == Delimiter::Parenthesis =>
        {
            Ok(predicate.stream())
        }
        _ => Err(RegistrationError::TargetWithoutCfg {
            manifest: manifest.to_owned(),
            dependency: dependency.to_owned(),
            target: target.to_owned(),
        }),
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
