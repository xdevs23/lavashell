// SPDX-License-Identifier: GPL-3.0-only
#![feature(rustc_private)]
#![forbid(unsafe_code)]

extern crate rustc_abi;
extern crate rustc_ast;
extern crate rustc_driver;
extern crate rustc_hir;
extern crate rustc_interface;
extern crate rustc_middle;
extern crate rustc_session;
extern crate rustc_span;

mod collect;
mod error;
mod extraction;
mod next_steps;
mod report;
mod wrapper;

use clap::Parser;
use collect::{CollectRun, DefaultFeatures};
use error::Error;
use lavashell_error_chain::message_chain;
use lavashell_reachability_analysis::{Run, find_unreachable_code};
use lavashell_reachability_facts::Collection;
use next_steps::next_step;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
enum Command {
    Collect {
        #[arg(long)]
        facts: PathBuf,
        #[arg(long)]
        target: Option<String>,
        #[arg(long = "package")]
        packages: Vec<String>,
        #[arg(long)]
        no_default_features: bool,
        #[arg(long)]
        source_root: Option<PathBuf>,
    },
    Report {
        #[arg(required = true)]
        runs: Vec<PathBuf>,
    },
}

enum Verdict {
    Clean,
    Findings,
    Undecided,
}

impl From<Verdict> for ExitCode {
    fn from(verdict: Verdict) -> Self {
        Self::from(match verdict {
            Verdict::Clean => 0,
            Verdict::Findings => 1,
            Verdict::Undecided => 2,
        })
    }
}

fn main() -> ExitCode {
    if let Some(collection) = std::env::var_os(Collection::VARIABLE) {
        return wrapper::compile(&PathBuf::from(collection));
    }
    match run(Command::parse()) {
        Ok(verdict) => verdict.into(),
        Err(error) => {
            eprintln!("{}\n{}", message_chain(&error), next_step(&error));
            Verdict::Undecided.into()
        }
    }
}

fn run(command: Command) -> Result<Verdict, Error> {
    match command {
        Command::Collect {
            facts,
            target,
            packages,
            no_default_features,
            source_root,
        } => {
            collect::collect(&CollectRun {
                run_directory: &facts,
                target: target.as_deref(),
                selected: &packages,
                default_features: if no_default_features {
                    DefaultFeatures::Disabled
                } else {
                    DefaultFeatures::Enabled
                },
                source_root: source_root.as_deref(),
            })?;
            Ok(Verdict::Clean)
        }
        Command::Report { runs } => {
            let runs = (runs.iter())
                .map(|directory| collect::read_run(directory))
                .collect::<Result<Vec<Run>, Error>>()?;
            let findings = find_unreachable_code(&runs);
            report::print(&findings);
            Ok(if findings.is_empty() {
                Verdict::Clean
            } else {
                Verdict::Findings
            })
        }
    }
}
