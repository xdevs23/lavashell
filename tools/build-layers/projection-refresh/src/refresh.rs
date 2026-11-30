// SPDX-License-Identifier: GPL-3.0-only
use crate::activations::missing_activations;
use crate::cargo::{Cargo, ResolvedRuns, RunSelections};
use crate::concurrency::run_concurrently;
use crate::error::Error;
use crate::files::{read_toml, write_json};
use crate::projection_start::{ProjectionStart, start_native_projection, start_package_projection};
use crate::seed::Seeds;
use lavashell_cargo_model::contract::{ProjectionContract, StubLayout};
use lavashell_cargo_model::lock::{CargoLock, LockedPackage};
use lavashell_cargo_model::manifest::PackageManifest;
use lavashell_cargo_model::projection::{
    Layer, LayerRun, ProjectionFile, RunActivations, SeedHash,
};
use lavashell_cargo_model::unit_graph::UnitGraph;
use lavashell_plan_check::{external_records, verify};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const CATALOG: &str = "nix/refresh-catalog.nix";

pub fn package_name(directory: &Path) -> Result<String, Error> {
    read_toml::<PackageManifest>(&directory.join("Cargo.toml"))
        .map(|manifest| manifest.package.name)
}

#[derive(Clone, Debug)]
pub struct PackageEntry {
    pub directory: String,
    pub package: String,
}

#[derive(Clone, Debug)]
struct LayeredPackage {
    entry: PackageEntry,
    layer: Layer,
    tested: Vec<String>,
}

#[derive(Serialize)]
struct CatalogArguments<'arguments> {
    root: &'arguments Path,
    projections: &'arguments Path,
    directories: Vec<&'arguments str>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LayerCatalog {
    needs_engine: BTreeMap<String, bool>,
    tested_crates: BTreeMap<String, Vec<String>>,
    native_names: Vec<String>,
}

pub struct Toolkit<'refresh> {
    pub cargo: &'refresh Cargo,
    pub seeds: Seeds<'refresh>,
    pub contract: &'refresh ProjectionContract,
    pub root: &'refresh Path,
}

impl Toolkit<'_> {
    fn resolve_seed_build(
        &self,
        relative: &str,
        layer: Layer,
        destination: &Path,
    ) -> Result<ResolvedRuns, Error> {
        let seed = self.seeds.write(relative, layer, destination)?;
        self.cargo.resolve_runs(
            destination,
            &RunSelections {
                build: &seed.selected_packages,
                test: &[],
            },
        )
    }

    fn seed_hash(&self, relative: &str, layer: Layer) -> Result<SeedHash, Error> {
        Ok(self.seeds.evaluate(relative, layer)?.seed_hash)
    }

    fn catalog(
        &self,
        entries: &[PackageEntry],
    ) -> Result<(Vec<LayeredPackage>, Vec<String>), Error> {
        let catalog: LayerCatalog = self.seeds.nix.evaluate(
            &self.root.join(CATALOG),
            &CatalogArguments {
                root: self.root,
                projections: self.seeds.projections,
                directories: entries
                    .iter()
                    .map(|entry| entry.directory.as_str())
                    .collect(),
            },
        )?;
        let layered = entries
            .iter()
            .map(|entry| {
                let incomplete = || Error::CatalogIncomplete {
                    directory: entry.directory.clone(),
                };
                let needs_engine = catalog
                    .needs_engine
                    .get(&entry.directory)
                    .copied()
                    .ok_or_else(incomplete)?;
                let tested = catalog
                    .tested_crates
                    .get(&entry.directory)
                    .cloned()
                    .ok_or_else(incomplete)?;
                Ok(LayeredPackage {
                    entry: entry.clone(),
                    layer: if needs_engine {
                        Layer::Engine
                    } else {
                        Layer::Registry
                    },
                    tested,
                })
            })
            .collect::<Result<_, Error>>()?;
        Ok((layered, catalog.native_names))
    }
}

fn engine_seed_lock(
    original: &CargoLock,
    baseline: &CargoLock,
    native_names: &[String],
) -> CargoLock {
    let external = baseline.external_packages().cloned();
    let local = original.local_packages().map(|package| LockedPackage {
        dependencies: package
            .dependencies
            .iter()
            .filter(|reference| {
                !reference
                    .package_name()
                    .is_some_and(|name| native_names.iter().any(|native| native == name))
            })
            .cloned()
            .collect(),
        ..package.clone()
    });
    CargoLock {
        version: baseline.version,
        package: external.chain(local).collect(),
    }
}

fn with_activation_members(
    lock: CargoLock,
    activations: &RunActivations,
    stub: &StubLayout,
) -> CargoLock {
    let absent_members: Vec<LockedPackage> = activations
        .keys()
        .filter_map(|run| stub.activations.get(run))
        .filter(|member| {
            !lock
                .local_packages()
                .any(|package| package.name == **member)
        })
        .map(|member| LockedPackage {
            name: member.clone(),
            version: stub.version.clone(),
            source: None,
            checksum: None,
            dependencies: Vec::new(),
        })
        .collect();
    CargoLock {
        package: lock.package.into_iter().chain(absent_members).collect(),
        ..lock
    }
}

struct LayerRefresh<'refresh> {
    toolkit: &'refresh Toolkit<'refresh>,
    original: &'refresh CargoLock,
    native_names: &'refresh [String],
    output: &'refresh Path,
    scratch: &'refresh Path,
}

impl LayerRefresh<'_> {
    fn projection_path(&self, entry: &PackageEntry) -> PathBuf {
        self.output.join(format!("{}.json", entry.package))
    }

    fn write(&self, entry: &PackageEntry, projection: &ProjectionFile) -> Result<(), Error> {
        write_json(&self.projection_path(entry), projection)
    }

    fn normal_destination(&self, entry: &PackageEntry) -> PathBuf {
        self.scratch.join(&entry.package).join("normal")
    }

    fn resolve_consumer_runs(&self, package: &LayeredPackage) -> Result<ResolvedRuns, Error> {
        let destination = self.normal_destination(&package.entry);
        let seed =
            self.toolkit
                .seeds
                .write(&package.entry.directory, Layer::Registry, &destination)?;
        self.toolkit.cargo.resolve_runs(
            &destination,
            &RunSelections {
                build: &seed.selected_packages,
                test: &package.tested,
            },
        )
    }

    fn resolve_engine_runs(
        &self,
        entry: &PackageEntry,
        destination: &Path,
    ) -> Result<ResolvedRuns, Error> {
        let seed = self
            .toolkit
            .seeds
            .write(&entry.directory, Layer::Engine, destination)?;
        self.toolkit.cargo.resolve_runs(
            destination,
            &RunSelections {
                build: &seed.selected_packages,
                test: &seed.tested_by_layer_above,
            },
        )
    }

    fn store_seed_hash(
        &self,
        package: &LayeredPackage,
        projection: &mut ProjectionFile,
    ) -> Result<(), Error> {
        let seed_hash = self
            .toolkit
            .seed_hash(&package.entry.directory, package.layer)?;
        projection
            .seed_hashes
            .record(&self.toolkit.cargo.target, package.layer, seed_hash);
        self.write(&package.entry, projection)
    }

    fn refresh_registry_layer(
        &self,
        package: &LayeredPackage,
        mut projection: ProjectionFile,
    ) -> Result<Option<usize>, Error> {
        projection.normal_lock = self
            .toolkit
            .resolve_seed_build(
                &package.entry.directory,
                Layer::Registry,
                &self.normal_destination(&package.entry),
            )?
            .lock;
        self.write(&package.entry, &projection)?;
        self.store_seed_hash(package, &mut projection)?;
        Ok(None)
    }

    fn refresh_engine_layer(
        &self,
        package: &LayeredPackage,
        mut projection: ProjectionFile,
    ) -> Result<Option<usize>, Error> {
        let entry = &package.entry;
        let mut features = RunActivations::new();
        projection.features = Some(features.clone());
        let baseline = projection.engine_lock.as_ref().unwrap_or(self.original);
        projection.engine_lock = Some(engine_seed_lock(self.original, baseline, self.native_names));
        self.write(entry, &projection)?;
        let consumer = self.resolve_consumer_runs(package)?;
        projection.normal_lock = consumer.lock.clone();
        self.write(entry, &projection)?;
        for attempt in 0.. {
            let destination = self
                .scratch
                .join(&entry.package)
                .join(format!("engine-{attempt}"));
            let engine = self.resolve_engine_runs(entry, &destination)?;
            let missing = missing_activations(&engine.graphs, &consumer.graphs)?;
            if missing.is_empty() {
                projection.engine_lock = Some(engine.lock);
                return self.finish_engine_layer(
                    package,
                    projection,
                    &engine.graphs,
                    &consumer.graphs,
                );
            }
            let before = features.clone();
            for (run, kinds) in missing {
                let run_features = features.entry(run).or_default();
                for (kind, dependencies) in kinds {
                    run_features.entry(kind).or_default().extend(dependencies);
                }
            }
            if features == before {
                return Err(Error::SharedFeaturesUnchanged {
                    package: entry.package.clone(),
                });
            }
            projection.engine_lock = Some(with_activation_members(
                engine.lock,
                &features,
                &self.toolkit.contract.stub,
            ));
            projection.features = Some(features.clone());
            self.write(entry, &projection)?;
        }
        Err(Error::SharedFeaturesUnchanged {
            package: entry.package.clone(),
        })
    }

    fn finish_engine_layer(
        &self,
        package: &LayeredPackage,
        mut projection: ProjectionFile,
        engine: &BTreeMap<LayerRun, UnitGraph>,
        consumer: &BTreeMap<LayerRun, UnitGraph>,
    ) -> Result<Option<usize>, Error> {
        let mut engine_units = 0;
        for (run, consumer_graph) in consumer {
            let engine_records = engine
                .get(run)
                .map(external_records)
                .transpose()?
                .unwrap_or_default();
            engine_units += verify(
                &engine_records,
                consumer_graph,
                &self.toolkit.contract.engine_root,
            )?
            .engine_units;
        }
        self.write(&package.entry, &projection)?;
        self.store_seed_hash(package, &mut projection)?;
        Ok(Some(engine_units))
    }

    fn refresh(&self, package: &LayeredPackage) -> Result<RefreshedPackage, Error> {
        let ProjectionStart {
            projection,
            unresolved_stored_crate,
        } = start_package_projection(
            &self.projection_path(&package.entry),
            package.layer,
            &self.toolkit.cargo.target,
            self.original,
        )?;
        match package.layer {
            Layer::Engine => self.refresh_engine_layer(package, projection),
            Layer::Registry => self.refresh_registry_layer(package, projection),
        }
        .map(|external_units| RefreshedPackage {
            package: package.entry.package.clone(),
            external_units,
            unresolved_stored_crate,
        })
        .map_err(|source| Error::Refresh {
            package: package.entry.package.clone(),
            source: Box::new(source),
        })
    }
}

pub struct RefreshedPackage {
    pub package: String,
    pub external_units: Option<usize>,
    pub unresolved_stored_crate: Option<LockedPackage>,
}

pub fn refresh_projections(
    toolkit: &Toolkit,
    entries: &[PackageEntry],
) -> Result<Vec<RefreshedPackage>, Error> {
    let contract = toolkit.contract;
    let original: CargoLock = read_toml(&toolkit.root.join("Cargo.lock"))?;
    let output = toolkit.seeds.projections;
    let native_path = output.join("native.json");
    let native_start = start_native_projection(&native_path, &original)?;
    let scratch = tempfile::tempdir().map_err(Error::TemporaryDirectory)?;
    let native_resolution = toolkit.resolve_seed_build(
        &contract.native_directory,
        Layer::Registry,
        &scratch.path().join("native"),
    )?;
    let mut native = native_start
        .projection
        .prepared(native_resolution.lock, &toolkit.cargo.target);
    write_json(&native_path, &native)?;
    let (packages, native_names) = toolkit.catalog(entries)?;
    let native_seed_hash = toolkit.seed_hash(&contract.native_directory, Layer::Registry)?;
    native
        .seed_hashes
        .record(&toolkit.cargo.target, Layer::Registry, native_seed_hash);
    write_json(&native_path, &native)?;
    let refresh = LayerRefresh {
        toolkit,
        original: &original,
        native_names: &native_names,
        output,
        scratch: scratch.path(),
    };
    let native_refresh = RefreshedPackage {
        package: package_name(&toolkit.root.join(&contract.native_directory))?,
        external_units: None,
        unresolved_stored_crate: native_start.unresolved_stored_crate,
    };
    let refreshed = run_concurrently(
        packages
            .iter()
            .map(|package| || refresh.refresh(package))
            .collect(),
    )?;
    Ok(std::iter::once(native_refresh).chain(refreshed).collect())
}

#[cfg(test)]
mod tests {
    use super::{engine_seed_lock, with_activation_members};
    use lavashell_cargo_model::contract::StubLayout;
    use lavashell_cargo_model::lock::{CargoLock, LockReference, LockedPackage};
    use lavashell_cargo_model::manifest::FeatureActivations;
    use lavashell_cargo_model::projection::{LayerRun, RunActivations};
    use std::collections::BTreeMap;

    fn local_package(name: &str, dependencies: &[&str]) -> LockedPackage {
        LockedPackage {
            name: name.to_owned(),
            version: "0.1.0".to_owned(),
            source: None,
            checksum: None,
            dependencies: dependencies
                .iter()
                .map(|&entry| LockReference::from(entry.to_owned()))
                .collect(),
        }
    }

    #[test]
    fn drops_only_readable_references_to_a_native_crate() {
        let svn_entry = "shell-core 1.0.0 (svn+https://svn.example.org/crates)";
        let original = CargoLock {
            version: 4,
            package: vec![
                local_package("app", &["shell-core", svn_entry, "serde"]),
                local_package("shell-core", &[]),
            ],
        };
        let baseline = CargoLock {
            version: 4,
            package: Vec::new(),
        };
        let seed = engine_seed_lock(&original, &baseline, &["shell-core".to_owned()]);
        assert_eq!(
            seed.package[0].dependencies,
            [
                LockReference::from(svn_entry.to_owned()),
                LockReference::from("serde".to_owned()),
            ]
        );
        assert!(matches!(
            seed.package[0].dependencies[0],
            LockReference::Unreadable(_)
        ));
    }

    fn stub_layout() -> StubLayout {
        StubLayout {
            version: "0.0.0".to_owned(),
            library: "src/lib.rs".to_owned(),
            build_script: "build.rs".to_owned(),
            main_source: "fn main() {}".to_owned(),
            library_source: String::new(),
            activations: BTreeMap::from([
                (LayerRun::Build, "build-run-activations".to_owned()),
                (LayerRun::Test, "test-run-activations".to_owned()),
            ]),
        }
    }

    #[test]
    fn locks_only_the_activation_members_of_runs_with_activations_once() {
        let lock = CargoLock {
            version: 4,
            package: vec![
                local_package("app", &[]),
                local_package("build-run-activations", &["serde"]),
            ],
        };
        let activations = RunActivations::from([
            (LayerRun::Build, FeatureActivations::new()),
            (LayerRun::Test, FeatureActivations::new()),
        ]);
        let locked = with_activation_members(lock.clone(), &activations, &stub_layout());
        let test_member = LockedPackage {
            version: "0.0.0".to_owned(),
            ..local_package("test-run-activations", &[])
        };
        assert_eq!(locked.package, [lock.package, vec![test_member]].concat());
        let without_test_run = with_activation_members(
            CargoLock {
                version: 4,
                package: Vec::new(),
            },
            &RunActivations::from([(LayerRun::Build, FeatureActivations::new())]),
            &stub_layout(),
        );
        assert_eq!(
            without_test_run
                .package
                .iter()
                .map(|package| package.name.as_str())
                .collect::<Vec<_>>(),
            ["build-run-activations"]
        );
    }
}
