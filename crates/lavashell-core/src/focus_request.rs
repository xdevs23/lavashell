// SPDX-License-Identifier: GPL-3.0-only
use crate::ui::{NodeTag, ViewTag};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FocusRequest {
    Tagged(NodeTag),
    Cleared,
}

#[derive(Clone)]
pub struct FocusRequests(Rc<RefCell<Option<FocusRequest>>>);

impl FocusRequests {
    pub(crate) fn new() -> Self {
        Self(Rc::default())
    }

    pub fn focus(&self, tag: impl ViewTag) {
        self.request(FocusRequest::Tagged(NodeTag::new(tag)));
    }

    pub fn clear_focus(&self) {
        self.request(FocusRequest::Cleared);
    }

    fn request(&self, request: FocusRequest) {
        *self.0.borrow_mut() = Some(request);
    }

    pub(crate) fn take(&self) -> Option<FocusRequest> {
        self.0.borrow_mut().take()
    }

    pub(crate) fn is_pending(&self) -> bool {
        self.0.borrow().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_request_replaces_an_earlier_one() {
        let requests = FocusRequests::new();
        requests.focus("search");
        requests.clear_focus();
        requests.focus("terminal");
        assert_eq!(
            requests.take(),
            Some(FocusRequest::Tagged(NodeTag::new("terminal")))
        );
        assert_eq!(requests.take(), None);
    }

    #[test]
    fn a_clone_requests_on_the_same_view() {
        let requests = FocusRequests::new();
        requests.clone().clear_focus();
        assert!(requests.is_pending());
    }
}
