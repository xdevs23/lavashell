// SPDX-License-Identifier: GPL-3.0-only
use lavashell_reachability_analysis::{
    Findings, UncompiledFeature, UnconstructedVariant, UnreachableFunction,
};
use lavashell_reachability_facts::{SourceFile, SourceLocation};
use std::fmt;

struct At<'location>(&'location SourceLocation);

impl fmt::Display for At<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let SourceLocation { file, line, column } = self.0;
        match file {
            SourceFile::Workspace(path) | SourceFile::OutsideWorkspace(path) => {
                write!(formatter, "{}", path.display())?;
            }
            SourceFile::BuildOutput { package, path } => {
                write!(formatter, "{package}:OUT_DIR/{}", path.display())?;
            }
        }
        write!(formatter, ":{line}:{column}")
    }
}

fn print_function(function: &UnreachableFunction) {
    println!(
        "{}: no entry point of non-test code reaches {}. Call it from non-test code or remove it",
        At(&function.location),
        function.name,
    );
}

fn print_variant(variant: &UnconstructedVariant) {
    let message = format!(
        "no non-test code constructs {}. Construct it in non-test code, or remove the variant and the code that handles it",
        variant.name,
    );
    match &variant.location {
        Some(location) => println!("{}: {message}", At(location)),
        None => println!("{message}"),
    }
    for read in &variant.reads {
        println!(
            "{}: this code handles {}, which no non-test code constructs. Remove it together with the variant",
            At(read),
            variant.name,
        );
    }
}

fn print_feature(feature: &UncompiledFeature) {
    println!(
        "{}: no non-test build compiles the feature {} of {}. Enable it from non-test code or remove it",
        feature.manifest.display(),
        feature.feature,
        feature.package,
    );
}

pub fn print(findings: &Findings) {
    for function in &findings.unreachable_functions {
        print_function(function);
    }
    for variant in &findings.unconstructed_variants {
        print_variant(variant);
    }
    for feature in &findings.uncompiled_features {
        print_feature(feature);
    }
}
