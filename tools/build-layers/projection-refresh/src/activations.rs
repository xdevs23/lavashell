// SPDX-License-Identifier: GPL-3.0-only
use crate::error::Error;
use lavashell_cargo_model::dependency_kind::DependencyKind;
use lavashell_cargo_model::fixed_flag::FixedFlag;
use lavashell_cargo_model::manifest::{ExactVersion, FeatureActivation, FeatureActivations};
use lavashell_cargo_model::projection::{LayerRun, RunActivations};
use lavashell_cargo_model::unit_graph::{TargetKind, Unit, UnitGraph, UnitIdentity};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashSet};

fn identity_without_features(unit: &Unit) -> UnitIdentity {
    UnitIdentity {
        features: Vec::new(),
        ..unit.identity()
    }
}

fn shared_libraries(graph: &UnitGraph) -> impl Iterator<Item = &Unit> {
    graph
        .units
        .iter()
        .filter(|unit| unit.pkg_id.is_external() && unit.target.kind == [TargetKind::Lib])
}

fn record_activation(activations: &mut FeatureActivations, unit: &Unit) -> Result<(), Error> {
    let (Some(name), Some(version)) = (unit.pkg_id.name(), unit.pkg_id.version()) else {
        return Err(Error::UnnamedPackage {
            package: Box::new(unit.pkg_id.clone()),
        });
    };
    let kind = match unit.platform {
        None => DependencyKind::Build,
        Some(_) => DependencyKind::Normal,
    };
    let activation = FeatureActivation {
        package: name.to_owned(),
        version: ExactVersion(version.to_owned()),
        default_features: FixedFlag,
        features: unit.features.clone(),
    };
    match activations
        .entry(kind)
        .or_default()
        .entry(activation.dependency_key())
    {
        Entry::Vacant(vacant) => {
            let _recorded: &mut FeatureActivation = vacant.insert(activation);
            Ok(())
        }
        Entry::Occupied(_) => Err(Error::PackageActivatedTwice {
            package: Box::new(unit.pkg_id.clone()),
            kind,
        }),
    }
}

fn find_missing_in_run(
    planned: &HashSet<UnitIdentity>,
    engine: Option<&UnitGraph>,
    consumer: &UnitGraph,
) -> Result<FeatureActivations, Error> {
    let built: HashSet<UnitIdentity> = engine
        .into_iter()
        .flat_map(shared_libraries)
        .map(Unit::identity)
        .collect();
    let mut activations = FeatureActivations::new();
    for unit in shared_libraries(consumer).filter(|unit| {
        planned.contains(&identity_without_features(unit)) && !built.contains(&unit.identity())
    }) {
        record_activation(&mut activations, unit)?;
    }
    Ok(activations)
}

pub fn missing_activations(
    engine: &BTreeMap<LayerRun, UnitGraph>,
    consumer: &BTreeMap<LayerRun, UnitGraph>,
) -> Result<RunActivations, Error> {
    let planned: HashSet<UnitIdentity> = engine
        .values()
        .flat_map(shared_libraries)
        .map(identity_without_features)
        .collect();
    let mut missing = RunActivations::new();
    for (&run, graph) in consumer {
        let activations = find_missing_in_run(&planned, engine.get(&run), graph)?;
        if !activations.is_empty() {
            let _first_round_of_run: Option<FeatureActivations> = missing.insert(run, activations);
        }
    }
    Ok(missing)
}

#[cfg(test)]
mod tests;
