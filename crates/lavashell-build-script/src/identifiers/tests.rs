// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_kebab_name_becomes_an_uppercase_constant_or_nothing() {
    let written = |name: &str| constant_identifier(name).map(|ident| ident.to_string());
    assert_eq!(
        written("hy-armenian_phonetic").as_deref(),
        Some("HY_ARMENIAN_PHONETIC")
    );
    assert_eq!(written("arrow-up-1").as_deref(), Some("ARROW_UP_1"));
    assert_eq!(written("1-arrow"), None);
    assert_eq!(written("a b"), None);
}
