// SPDX-License-Identifier: GPL-3.0-only
use super::View;
use super::input::InputRouting;
use crate::ui::NodeId;
use std::collections::BTreeSet;

struct OpenedModal {
    modal: NodeId,
    focus_before: Option<NodeId>,
}

#[derive(Default)]
pub(super) struct ModalFocusReturns {
    opened: Vec<OpenedModal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModalFocusMove {
    IntoOpened(NodeId),
    BackTo(Option<NodeId>),
}

impl ModalFocusReturns {
    fn follow(
        &mut self,
        topmost: Option<NodeId>,
        shown: &BTreeSet<NodeId>,
        focus: Option<NodeId>,
    ) -> Option<ModalFocusMove> {
        let mut closed_focus = None;
        self.opened.retain_mut(|opened| {
            let open = shown.contains(&opened.modal);
            if !open {
                closed_focus = closed_focus.or(Some(opened.focus_before));
            } else if let Some(focus_before) = closed_focus.take() {
                opened.focus_before = focus_before;
            }
            open
        });
        match topmost {
            Some(modal) if self.opened.iter().all(|opened| opened.modal != modal) => {
                self.opened.push(OpenedModal {
                    modal,
                    focus_before: closed_focus.unwrap_or(focus),
                });
                Some(ModalFocusMove::IntoOpened(modal))
            }
            _ => closed_focus.map(ModalFocusMove::BackTo),
        }
    }
}

impl View {
    pub(super) fn follow_modal_focus(&mut self, incoming_focus: Option<NodeId>) {
        if self.tree_index.modals().is_empty() && self.routing.modal_focus.opened.is_empty() {
            return;
        }
        let shown = self.shown_modals();
        let routing = &mut self.routing;
        let topmost = routing.modal_root;
        let Some(moved) = routing.modal_focus.follow(topmost, &shown, incoming_focus) else {
            return;
        };
        let focus = match moved {
            ModalFocusMove::IntoOpened(modal) => routing.first_focus_in(modal),
            ModalFocusMove::BackTo(focus) => (focus.filter(|&node| routing.takes_focus(node)))
                .or_else(|| topmost.and_then(|modal| routing.first_focus_in(modal))),
        };
        routing.focus.move_to(focus);
    }
}

impl InputRouting {
    fn first_focus_in(&self, modal: NodeId) -> Option<NodeId> {
        (self.hits.iter())
            .find(|hit| hit.focusable && hit.input.is_some())
            .or_else(|| {
                (self.hits.iter())
                    .find(|hit| hit.focusable && hit.id != modal && hit.gestures.activates())
            })
            .map(|hit| hit.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TERMINAL: NodeId = NodeId(1);
    const SHEET: NodeId = NodeId(10);
    const SHEET_BUTTON: NodeId = NodeId(11);
    const CONFIRMATION: NodeId = NodeId(20);

    fn shown(modals: &[NodeId]) -> BTreeSet<NodeId> {
        modals.iter().copied().collect()
    }

    fn opened_sheet_over_terminal() -> ModalFocusReturns {
        let mut returns = ModalFocusReturns::default();
        let opened = returns.follow(Some(SHEET), &shown(&[SHEET]), Some(TERMINAL));
        assert_eq!(opened, Some(ModalFocusMove::IntoOpened(SHEET)));
        returns
    }

    #[test]
    fn a_modal_that_stays_on_top_moves_no_focus() {
        let mut returns = opened_sheet_over_terminal();
        let open = shown(&[SHEET]);
        assert_eq!(returns.follow(Some(SHEET), &open, Some(SHEET_BUTTON)), None);
    }

    #[test]
    fn closing_a_lower_modal_hands_its_return_to_the_modal_above() {
        let mut returns = opened_sheet_over_terminal();
        let both = shown(&[SHEET, CONFIRMATION]);
        let confirmed = returns.follow(Some(CONFIRMATION), &both, Some(SHEET_BUTTON));
        assert_eq!(confirmed, Some(ModalFocusMove::IntoOpened(CONFIRMATION)));
        let confirmation = shown(&[CONFIRMATION]);
        let unchanged = returns.follow(Some(CONFIRMATION), &confirmation, Some(SHEET_BUTTON));
        assert_eq!(unchanged, None);
        let closed = returns.follow(None, &shown(&[]), None);
        assert_eq!(closed, Some(ModalFocusMove::BackTo(Some(TERMINAL))));
    }

    #[test]
    fn a_modal_replacing_another_returns_to_the_focus_before_both() {
        let mut returns = opened_sheet_over_terminal();
        let replaced = shown(&[CONFIRMATION]);
        let opened = returns.follow(Some(CONFIRMATION), &replaced, Some(SHEET_BUTTON));
        assert_eq!(opened, Some(ModalFocusMove::IntoOpened(CONFIRMATION)));
        let closed = returns.follow(None, &shown(&[]), None);
        assert_eq!(closed, Some(ModalFocusMove::BackTo(Some(TERMINAL))));
    }
}
