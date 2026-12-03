// SPDX-License-Identifier: GPL-3.0-only
// https://doc.rust-lang.org/cargo/reference/config.html#buildrustc-workspace-wrapper
use crate::collect::read_collection;
use crate::error::Error;
use crate::extraction::{CrateUnit, crate_facts};
use crate::next_steps::next_step;
use lavashell_error_chain::message_chain;
use lavashell_reachability_facts::write_crate_facts;
use rustc_driver::{Callbacks, Compilation};
use rustc_interface::interface;
use rustc_middle::ty::TyCtxt;
use rustc_span::def_id::LOCAL_CRATE;
use std::env::VarError;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const PACKAGE_VARIABLE: &str = "CARGO_PKG_NAME";
const BUILD_OUTPUT_VARIABLE: &str = "OUT_DIR";
const CRATE_NAME_OPTION: &str = "--crate-name";
const SYSROOT_OPTION: &str = "--sysroot";

struct FactsCallbacks<'run> {
    unit: CrateUnit<'run>,
    failure: Option<Error>,
}

impl Callbacks for FactsCallbacks<'_> {
    fn after_analysis(&mut self, _compiler: &interface::Compiler, tcx: TyCtxt<'_>) -> Compilation {
        let facts = crate_facts(tcx, &self.unit);
        let unit = format!(
            "{}-{:016x}",
            facts.crate_name,
            tcx.stable_crate_id(LOCAL_CRATE).as_u64()
        );
        match write_crate_facts(self.unit.collection, &unit, &facts) {
            Ok(()) => Compilation::Continue,
            Err(error) => {
                self.failure = Some(error.into());
                Compilation::Stop
            }
        }
    }
}

fn sysroot(compiler: &str) -> Result<String, Error> {
    let output = Command::new(compiler)
        .args(["--print", "sysroot"])
        .output()
        .map_err(Error::StartCompiler)?;
    if !output.status.success() {
        return Err(Error::Sysroot {
            status: output.status,
        });
    }
    let sysroot = String::from_utf8(output.stdout).map_err(Error::SysrootNotUtf8)?;
    Ok(sysroot.trim_end().to_owned())
}

fn pass_through(compiler: &str, arguments: &[String]) -> Result<ExitCode, Error> {
    let status = Command::new(compiler)
        .args(arguments)
        .status()
        .map_err(Error::StartCompiler)?;
    Ok(status
        .code()
        .map_or(ExitCode::FAILURE, |code| match u8::try_from(code) {
            Ok(code) => ExitCode::from(code),
            Err(_status_outside_the_range_of_an_exit_code) => ExitCode::FAILURE,
        }))
}

fn arguments() -> Result<Vec<String>, Error> {
    (std::env::args_os())
        .map(|argument| {
            argument
                .into_string()
                .map_err(|argument| Error::ArgumentNotUtf8 {
                    argument: argument.to_string_lossy().into_owned(),
                })
        })
        .collect()
}

fn compile_recording(collection_path: &Path) -> Result<ExitCode, Error> {
    let arguments = arguments()?;
    let [_wrapper, compiler, compiler_arguments @ ..] = arguments.as_slice() else {
        return Err(Error::MissingCompiler);
    };
    let package = match std::env::var(PACKAGE_VARIABLE) {
        Ok(package) => Some(package),
        Err(VarError::NotPresent) => None,
        Err(VarError::NotUnicode(name)) => {
            return Err(Error::PackageNameNotUtf8 {
                variable: PACKAGE_VARIABLE,
                name: name.to_string_lossy().into_owned(),
            });
        }
    };
    let collection = read_collection(collection_path)?;
    let compiles_crate = compiler_arguments
        .iter()
        .any(|argument| argument == CRATE_NAME_OPTION);
    let Some(package) = package.filter(|package| compiles_crate && collection.records(package))
    else {
        return pass_through(compiler, compiler_arguments);
    };
    let mut driver_arguments = vec![compiler.clone()];
    driver_arguments.extend_from_slice(compiler_arguments);
    if !compiler_arguments
        .iter()
        .any(|argument| argument == SYSROOT_OPTION)
    {
        driver_arguments.extend([SYSROOT_OPTION.to_owned(), sysroot(compiler)?]);
    }
    let build_output = std::env::var_os(BUILD_OUTPUT_VARIABLE).map(PathBuf::from);
    let mut callbacks = FactsCallbacks {
        unit: CrateUnit {
            collection: &collection,
            package: &package,
            build_output: build_output.as_deref(),
        },
        failure: None,
    };
    let code = rustc_driver::catch_with_exit_code(|| {
        rustc_driver::run_compiler(&driver_arguments, &mut callbacks);
    });
    match callbacks.failure {
        Some(error) => Err(error),
        None => Ok(code),
    }
}

pub fn compile(collection_path: &Path) -> ExitCode {
    compile_recording(collection_path).unwrap_or_else(|error| {
        eprintln!("{}\n{}", message_chain(&error), next_step(&error));
        ExitCode::FAILURE
    })
}
