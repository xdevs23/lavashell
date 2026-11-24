// SPDX-License-Identifier: GPL-3.0-only
use crate::error::NextStep;
use lavashell_cargo_model::build_message::BuildKind;
use lavashell_plan_check::stub_layer_reuse::{RecompileCause, RecompiledUnit};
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
            RecompileCause::UnplannedVariant => write!(
                formatter,
                "This build compiled the target {target} of {package} with the features [{features}], \
                 which the stub layer recorded in {record} never built with these features in this kind of build."
            ),
            RecompileCause::DependenciesResolvedDifferently => write!(
                formatter,
                "This build compiled the target {target} of {package} with the features [{features}] \
                 under another hash than the stub layer recorded in {record}, because the dependencies used by the target resolved differently."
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
