// SPDX-License-Identifier: GPL-3.0-only
// https://doc.rust-lang.org/reference/patterns.html#path-patterns
use super::collector::{Evaluation, UseCollector};
use rustc_hir::def::{DefKind, Res};
use rustc_hir::intravisit::{self, Visitor};
use rustc_hir::{Expr, ExprKind, HirId, PatExpr, PatExprKind, QPath};
use rustc_middle::ty::TypeckResults;
use rustc_span::def_id::LocalDefId;

struct ConstantPaths<'collector, 'run, 'tcx> {
    collector: &'collector mut UseCollector<'run, 'tcx>,
    typeck: &'tcx TypeckResults<'tcx>,
}

pub(super) fn collect_constant_paths(collector: &mut UseCollector<'_, '_>, owner: LocalDefId) {
    let tcx = collector.tcx();
    if !tcx.has_typeck_results(owner) {
        return;
    }
    let Some(body) = tcx.hir_maybe_body_owned_by(owner) else {
        return;
    };
    let typeck = tcx.typeck(owner);
    ConstantPaths { collector, typeck }.visit_body(body);
}

impl ConstantPaths<'_, '_, '_> {
    fn use_path(&mut self, path: &QPath<'_>, id: HirId, evaluation: Evaluation) {
        if let Res::Def(DefKind::Const { .. } | DefKind::AssocConst { .. }, constant) =
            self.typeck.qpath_res(path, id)
        {
            self.collector
                .use_constant(constant, self.typeck.node_args(id), evaluation);
        }
    }
}

impl<'tcx> Visitor<'tcx> for ConstantPaths<'_, '_, 'tcx> {
    fn visit_expr(&mut self, expression: &'tcx Expr<'tcx>) {
        if let ExprKind::Path(path) = &expression.kind {
            self.use_path(path, expression.hir_id, Evaluation::Runtime);
        }
        intravisit::walk_expr(self, expression);
    }

    fn visit_pat_expr(&mut self, expression: &'tcx PatExpr<'tcx>) {
        if let PatExprKind::Path(path) = &expression.kind {
            self.use_path(path, expression.hir_id, Evaluation::CompileTime);
        }
        intravisit::walk_pat_expr(self, expression);
    }
}
