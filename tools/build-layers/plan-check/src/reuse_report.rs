// SPDX-License-Identifier: GPL-3.0-only
use crate::error::NextStep;
use lavashell_cargo_model::build_message::BuildKind;
use lavashell_plan_check::stub_layer_reuse::{RecompileCause, RecompiledUnit, UnitBelowUse};
use std::collections::BTreeSet;
use std::fmt;

pub struct RecompileReport<'report, 'records> {
    pub unit: &'report RecompiledUnit<'records>,
    pub build_kinds: &'report BTreeSet<BuildKind>,
}

fn build_kinds_sentence(build_kinds: &BTreeSet<BuildKind>) -> &'static str {
    match (
        build_kinds.contains(&BuildKind::Full),
        build_kinds.contains(&BuildKind::CheckOnly),
    ) {
        (true, true) => " Cargo compiled this unit in a full build and in a check-only build.",
        (true, false) => " Cargo compiled this unit in a full build.",
        (false, true) => " Cargo compiled this unit in a check-only build.",
        (false, false) => "",
    }
}

fn unit_below_use_sentence(unit_below: UnitBelowUse) -> &'static str {
    match unit_below {
        UnitBelowUse::StillUsed => {
            "This build still uses the unit of the stub layer next to this one."
        }
        UnitBelowUse::NoLongerUsed => "This build no longer uses the unit of the stub layer.",
    }
}

impl fmt::Display for RecompileReport<'_, '_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let RecompiledUnit {
            unit,
            stub_layer_record,
            cause,
        } = self.unit;
        let target = &unit.target.name;
        let package = &unit.package_id;
        let features = unit.features.join(", ");
        let record = stub_layer_record.display();
        match cause {
            RecompileCause::UnplannedProfile => write!(
                formatter,
                "This build compiled the target {target} of {package} with the features [{features}] under a profile. \
                 The stub layer recorded in {record} never built that target under that profile in this kind of build."
            ),
            RecompileCause::OtherFeatures { unit_below } => write!(
                formatter,
                "This build compiled the target {target} of {package} with the features [{features}], \
                 which the stub layer recorded in {record} built only with other features in this kind of build. {}",
                unit_below_use_sentence(*unit_below)
            ),
            RecompileCause::OtherHash { unit_below } => write!(
                formatter,
                "This build compiled the target {target} of {package} with the features [{features}] \
                 under another hash than the unit with the same profile and features that the stub layer recorded in {record} built in this kind of build. {} \
                 The build records name no platform for a unit, so the plan check cannot tell whether this build needs the target \
                 for a platform that the stub layer did not build it for, or the dependencies used by the target resolved differently.",
                unit_below_use_sentence(*unit_below)
            ),
            RecompileCause::PlannedUnitRebuilt => write!(
                formatter,
                "This build compiled the target {target} of {package} with the features [{features}] again, \
                 although the stub layer recorded in {record} built that same unit under the same hash."
            ),
        }?;
        write!(
            formatter,
            "{} {}",
            build_kinds_sentence(self.build_kinds),
            NextStep::from(*cause)
        )
    }
}
