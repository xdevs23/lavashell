// SPDX-License-Identifier: GPL-3.0-only
use crate::error::Error;
use crate::files::read_toml;
use lavashell_cargo_model::lock::CargoLock;
use lavashell_cargo_model::projection::LayerRun;
use lavashell_cargo_model::unit_graph::UnitGraph;
use lavashell_command_output::json::read_json_output;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

const PROGRAM: &str = "cargo";

pub struct Cargo {
    pub target: String,
    pub profile: String,
}

pub struct RunSelections<'packages> {
    pub build: &'packages [String],
    pub test: &'packages [String],
}

impl RunSelections<'_> {
    fn packages(&self, run: LayerRun) -> &[String] {
        match run {
            LayerRun::Build => self.build,
            LayerRun::Test => self.test,
        }
    }
}

pub struct ResolvedRuns {
    pub graphs: BTreeMap<LayerRun, UnitGraph>,
    pub lock: CargoLock,
}

fn subcommand(run: LayerRun) -> &'static [&'static str] {
    match run {
        LayerRun::Build => &["build"],
        LayerRun::Test => &["test", "--no-run"],
    }
}

impl Cargo {
    fn unit_graph(
        &self,
        directory: &Path,
        run: LayerRun,
        packages: &[String],
    ) -> Result<UnitGraph, Error> {
        read_json_output(
            Command::new(PROGRAM)
                .current_dir(directory)
                .env("RUSTC_BOOTSTRAP", "1")
                .env("CARGO_TARGET_DIR", directory.join("target"))
                .args(subcommand(run))
                .args(
                    packages
                        .iter()
                        .flat_map(|package| ["--package", package.as_str()]),
                )
                .args(["--unit-graph", "-Z", "unstable-options", "--offline"])
                .args(["--profile", &self.profile, "--target", &self.target]),
        )
        .map_err(Error::Cargo)
    }

    pub fn resolve_runs(
        &self,
        directory: &Path,
        selections: &RunSelections,
    ) -> Result<ResolvedRuns, Error> {
        let graphs = LayerRun::ALL
            .into_iter()
            .map(|run| (run, selections.packages(run)))
            .filter(|(_, packages)| !packages.is_empty())
            .map(|(run, packages)| Ok((run, self.unit_graph(directory, run, packages)?)))
            .collect::<Result<_, Error>>()?;
        let lock = read_toml(&directory.join("Cargo.lock"))?;
        Ok(ResolvedRuns { graphs, lock })
    }
}
