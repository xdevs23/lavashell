// SPDX-License-Identifier: GPL-3.0-only
const PACKAGE_FLAG: &str = "--package";
const COMPILE_ONLY_FLAG: &str = "--no-run";

#[must_use]
pub fn packages_selected_by(flags: &[String]) -> Vec<&str> {
    flags
        .windows(2)
        .filter_map(|pair| match pair {
            [flag, package] if flag == PACKAGE_FLAG => Some(package.as_str()),
            _ => None,
        })
        .collect()
}

#[must_use]
pub fn compiles_tests_only(test_flags: &[String]) -> bool {
    test_flags.iter().any(|flag| flag == COMPILE_ONLY_FLAG)
}
