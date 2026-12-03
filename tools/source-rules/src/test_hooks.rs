// SPDX-License-Identifier: GPL-3.0-only
use crate::error::Error;
use crate::findings::Report;
use crate::metadata::{Package, Workspaces};
use crate::modules::{Crate, Sources};
use lavashell_enum_values::enum_with_values;
use std::fmt;

mod conditions;
mod includes;
mod manifests;

const TEST_WORD_PREFIX: &str = "test";

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TestConfiguration {
        Test,
        Doctest,
    }

    const ALL;
}

impl TestConfiguration {
    fn name(self) -> &'static str {
        match self {
            Self::Test => "test",
            Self::Doctest => "doctest",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|configuration| configuration.name() == name)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum TestHook {
    Condition {
        configuration: TestConfiguration,
    },
    FeatureCondition {
        feature: String,
    },
    Feature {
        feature: String,
    },
    Dependency {
        name: String,
    },
    DependencyCondition {
        name: String,
        configuration: TestConfiguration,
    },
    TemplateCondition,
    UnresolvedInclude,
}

impl fmt::Display for TestHook {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Condition { configuration } => write!(
                formatter,
                concat!(
                    "move the code into a module declared with `#[cfg(test)] mod`. Non-test code runs ",
                    "the same path whether tests exist or not, so outside such a module no `cfg`, ",
                    "`cfg_attr` or `cfg!` condition names `{}`",
                ),
                configuration.name(),
            ),
            Self::FeatureCondition { feature } => write!(
                formatter,
                "remove the condition on the feature {feature}. Non-test code never compiles differently for tests",
            ),
            Self::Feature { feature } => write!(
                formatter,
                "remove the feature {feature}. A non-test crate offers tests no hook of their own, so tests use the API that apps use",
            ),
            Self::Dependency { name } => write!(
                formatter,
                "move {name} to the dev-dependencies. Its manifest marks it as a test crate, which non-test code never depends on",
            ),
            Self::DependencyCondition {
                name,
                configuration,
            } => write!(
                formatter,
                "remove the `{}` condition from the dependency {name}. Cargo never sets `{}` when it picks dependencies, and a dependency that only tests use belongs in the dev-dependencies",
                configuration.name(),
                configuration.name(),
            ),
            Self::TemplateCondition => formatter.write_str(concat!(
                "write the condition out in the macro. A `cfg`, `cfg_attr` or `cfg!` condition built from ",
                "macro input hides what it names from this check, so it could name `test`",
            )),
            Self::UnresolvedInclude => formatter.write_str(concat!(
                "include the file by a literal path, or by `concat!(env!(\"CARGO_MANIFEST_DIR\"), ...)` ",
                "or `concat!(env!(\"OUT_DIR\"), ...)` with literal parts, so this check reads the code it includes",
            )),
        }
    }
}

fn is_test_feature(feature: &str) -> bool {
    (feature.split(['-', '_'])).any(|word| word.starts_with(TEST_WORD_PREFIX))
}

pub fn test_hook_report(workspaces: &Workspaces<'_>, sources: &Sources) -> Result<Report, Error> {
    let packages: Vec<&Package> = workspaces.packages().collect();
    let mut findings = manifests::manifest_findings(&packages)?;
    let mut checked = 0;
    for package in packages.iter().filter(|package| !package.is_test()) {
        let package_directory = package
            .directory()
            .ok_or_else(|| Error::NoParentDirectory {
                path: package.manifest_path.clone(),
            })?;
        for root in package.non_test_crate_roots() {
            let crate_files = Crate::read(root, sources)?;
            let included = includes::with_included(
                crate_files.non_test_sources(),
                package_directory,
                sources,
            )?;
            findings.extend(included.findings);
            for source in included.sources {
                findings.extend(conditions::condition_findings(source)?);
                checked += 1;
            }
        }
    }
    findings.sort_by(|first, second| (&first.path, first.line).cmp(&(&second.path, second.line)));
    findings.dedup();
    Ok(Report { findings, checked })
}
