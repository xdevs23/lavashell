// SPDX-License-Identifier: GPL-3.0-only
use super::{Extraction, item_key, item_name};
use collector::UseCollector;
use lavashell_reachability_facts::{Body, BodyKind, ItemKey, VariantRead};
use rustc_hir::def::DefKind;
use rustc_middle::ty::{InstanceKind, TyCtxt};
use rustc_span::def_id::{DefId, LocalDefId};
use rustc_span::kw;

mod collector;
mod mir;
mod paths;

pub(super) fn body_facts(extraction: Extraction<'_, '_>) -> Vec<Body> {
    (extraction.tcx.mir_keys(()).iter())
        .filter_map(|definition| body_of(extraction, *definition))
        .collect()
}

fn body_kind(tcx: TyCtxt<'_>, definition: DefId) -> Option<BodyKind> {
    match tcx.def_kind(definition) {
        DefKind::Fn | DefKind::AssocFn => Some(BodyKind::Function),
        DefKind::Closure | DefKind::SyntheticCoroutineBody => Some(BodyKind::Closure),
        DefKind::Const { .. } if tcx.opt_item_name(definition) == Some(kw::Underscore) => {
            Some(BodyKind::UnnamedConstant)
        }
        DefKind::Const { .. } | DefKind::AssocConst { .. } => Some(BodyKind::Constant),
        DefKind::AnonConst => Some(BodyKind::ConstantExpression),
        DefKind::Static { .. } => Some(BodyKind::Static),
        _ => None,
    }
}

fn evaluates_its_constant_expressions(tcx: TyCtxt<'_>, definition: DefId) -> bool {
    body_kind(tcx, definition).is_some()
        || matches!(
            tcx.def_kind(definition),
            DefKind::Struct | DefKind::Enum | DefKind::Union
        )
}

fn evaluated_with(tcx: TyCtxt<'_>, constant_expression: DefId) -> Option<ItemKey> {
    std::iter::successors(tcx.opt_parent(constant_expression), |ancestor| {
        tcx.opt_parent(*ancestor)
    })
    .find(|ancestor| evaluates_its_constant_expressions(tcx, *ancestor))
    .map(|owner| item_key(tcx, owner))
}

fn body_of(extraction: Extraction<'_, '_>, local: LocalDefId) -> Option<Body> {
    let tcx = extraction.tcx;
    let definition = local.to_def_id();
    let kind = body_kind(tcx, definition)?;
    let body = tcx.instance_mir(InstanceKind::Item(definition));
    let mut collector = UseCollector::new(extraction, body.typing_env(tcx));
    let mut reads = Vec::new();
    let promoted = tcx.promoted_mir(definition);
    for body in std::iter::once(body).chain(promoted.iter()) {
        reads.extend(mir::collect_uses(&mut collector, body));
    }
    paths::collect_constant_paths(&mut collector, local);
    let variant_reads = (reads.into_iter())
        .filter_map(|(variant, span)| {
            Some(VariantRead {
                variant: item_key(tcx, variant),
                location: extraction.source_location(span)?,
            })
        })
        .collect();
    Some(Body {
        key: item_key(tcx, definition),
        kind,
        origin: extraction.code_origin(definition),
        name: item_name(tcx, definition),
        location: extraction.source_location(tcx.def_span(definition)),
        evaluated_with: (kind == BodyKind::ConstantExpression)
            .then(|| evaluated_with(tcx, definition))
            .flatten(),
        uses: collector.used.keys(tcx),
        variant_reads,
    })
}
