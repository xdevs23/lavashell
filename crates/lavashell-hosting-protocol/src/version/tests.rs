// SPDX-License-Identifier: GPL-3.0-only

use super::{
    AgreedVersion, ImplementedVersion, PROTOCOL_VERSION, ProtocolVersion, SupportedVersions,
};
use std::num::NonZeroU32;

fn version(number: u32) -> Option<ProtocolVersion> {
    NonZeroU32::new(number).map(ProtocolVersion)
}

#[test]
fn the_host_agrees_on_every_version_it_implements() {
    for implemented in ImplementedVersion::ALL {
        assert_eq!(
            SupportedVersions::HOST.agree(implemented.number()),
            Ok(AgreedVersion(implemented))
        );
    }
}

#[test]
fn the_host_implements_its_current_version_and_at_most_the_one_before_it() {
    let numbers = ImplementedVersion::ALL.map(|implemented| implemented.number().0.get());
    let current = PROTOCOL_VERSION.0.get();
    assert!(
        numbers
            .iter()
            .all(|&number| number == current || number + 1 == current)
    );
    assert!(numbers.contains(&current));
    assert_eq!(SupportedVersions::HOST.newest, PROTOCOL_VERSION);
}

#[test]
fn the_host_refuses_versions_it_does_not_implement_and_names_its_own() {
    let newest = SupportedVersions::HOST.newest.0.get();
    let oldest = SupportedVersions::HOST.oldest.0.get();
    let not_implemented = [oldest - 1, newest + 1, u32::MAX].map(version);
    for offered in not_implemented.into_iter().flatten() {
        let refused = SupportedVersions::HOST
            .agree(offered)
            .map_err(|refusal| (refusal.offered, refusal.supported));
        assert_eq!(refused, Err((offered, SupportedVersions::HOST)));
    }
}
