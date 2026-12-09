// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn the_host_offers_accessibility_and_input_methods_on_its_single_output() {
    assert_eq!(
        WebHost::capabilities(),
        BTreeSet::from([Capability::Accessibility, Capability::InputMethods])
    );
    let facts = WebHost::new(OUTPUT, ShortcutModifier::Meta).host_facts();
    assert_eq!(facts.outputs, [OUTPUT]);
    assert!(!facts.reports_presentation);
}

#[test]
fn the_media_queries_report_every_preference() {
    let host = WebHost::new(OUTPUT, ShortcutModifier::Control);
    let matches = MediaQueryMatches::new([MediaQuery::PrefersReducedMotion]);
    assert_eq!(
        seen(host.change_preferences(matches)),
        [Seen::Local, Seen::Local, Seen::Local, Seen::Local]
    );
}
