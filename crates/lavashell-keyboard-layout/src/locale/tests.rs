// SPDX-License-Identifier: GPL-3.0-only
use icu_locale_core::langid;

use super::*;

#[test]
fn a_locale_written_with_a_deprecated_language_code_becomes_the_current_code() {
    assert_eq!(canonical_locale(langid!("tl-PH")), langid!("fil-PH"));
    assert_eq!(canonical_locale(langid!("de-AT")), langid!("de-AT"));
}
