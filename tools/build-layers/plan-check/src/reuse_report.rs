// SPDX-License-Identifier: GPL-3.0-only
use crate::error::NextStep;
use lavashell_cargo_model::build_message::{ArtifactProfile, BuildKind, CompiledUnit, OptLevel};
use lavashell_cargo_model::unit_graph::{DebugInfo, RuntimeChecks};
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

fn unit_below_use_sentence(use_of_unit_below: UnitBelowUse) -> &'static str {
    match use_of_unit_below {
        UnitBelowUse::StillUsed => {
            "This build still uses the unit that the stub layer next to this one built."
        }
        UnitBelowUse::NoLongerUsed => {
            "This build no longer uses the unit that the stub layer built."
        }
    }
}

struct ProfileSettings<'profile>(&'profile ArtifactProfile);

impl fmt::Display for ProfileSettings<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ArtifactProfile {
            opt_level,
            debuginfo,
            runtime_checks:
                RuntimeChecks {
                    debug_assertions,
                    overflow_checks,
                },
            test,
        } = self.0;
        match opt_level {
            OptLevel::Level(level) => write!(formatter, "[opt-level = {level}"),
            OptLevel::Named(name) => write!(formatter, "[opt-level = \"{name}\""),
        }?;
        match debuginfo {
            Some(DebugInfo::Level(level)) => write!(formatter, ", debug = {level}"),
            Some(DebugInfo::Named(name)) => write!(formatter, ", debug = \"{name}\""),
            None => Ok(()),
        }?;
        write!(
            formatter,
            ", debug-assertions = {debug_assertions}, overflow-checks = {overflow_checks}, test = {test}]"
        )
    }
}

struct ProfileSettingsList<'list, 'records>(&'list BTreeSet<&'records ArtifactProfile>);

impl fmt::Display for ProfileSettingsList<'_, '_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let settings: Vec<String> = self
            .0
            .iter()
            .map(|profile| ProfileSettings(profile).to_string())
            .collect();
        formatter.write_str(&settings.join(", "))
    }
}

struct UnitCompiledUnderProfile<'unit>(&'unit CompiledUnit);

impl fmt::Display for UnitCompiledUnderProfile<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let CompiledUnit {
            package_id,
            target,
            profile,
            features,
        } = self.0;
        write!(
            formatter,
            "This build compiled the target {} of {package_id} with the features [{}] under the profile settings {}.",
            target.name,
            features.join(", "),
            ProfileSettings(profile)
        )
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
            RecompileCause::UnplannedTarget => write!(
                formatter,
                "{} The stub layer recorded in {record} never built that target in this kind of build.",
                UnitCompiledUnderProfile(unit)
            ),
            RecompileCause::UnplannedProfile { profiles_below } => write!(
                formatter,
                "{} The stub layer recorded in {record} built that target in this kind of build \
                 only under the profile settings {}.",
                UnitCompiledUnderProfile(unit),
                ProfileSettingsList(profiles_below)
            ),
            RecompileCause::OtherFeatures { use_of_unit_below } => write!(
                formatter,
                "This build compiled the target {target} of {package} with the features [{features}], \
                 which the stub layer recorded in {record} built only with other features in this kind of build. {}",
                unit_below_use_sentence(*use_of_unit_below)
            ),
            RecompileCause::OtherHash { use_of_unit_below } => write!(
                formatter,
                "This build compiled the target {target} of {package} with the features [{features}] \
                 under another hash than the unit with the same profile and features that the stub layer recorded in {record} built in this kind of build. {} \
                 The build records do not contain a platform for each unit, so the plan check cannot tell whether this build needs the target \
                 for a platform that the stub layer did not build it for, or the dependencies used by the target resolved differently.",
                unit_below_use_sentence(*use_of_unit_below)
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
            NextStep::from(cause)
        )
    }
}

#[cfg(test)]
mod tests;
