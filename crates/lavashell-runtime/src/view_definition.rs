// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::platform::PlatformFacts;
use lavashell_core::ui::Ui;
use lavashell_core::view::View;
use std::cell::RefCell;
use std::rc::Rc;

type Compose = RefCell<dyn FnMut(&mut Ui)>;

#[derive(Clone)]
pub(crate) struct ViewDefinition(Rc<Compose>);

impl ViewDefinition {
    pub fn new(compose: impl FnMut(&mut Ui) + 'static) -> Self {
        Self(Rc::new(RefCell::new(compose)))
    }

    pub fn view(&self, platform: PlatformFacts) -> View {
        let compose = Rc::clone(&self.0);
        View::new(platform, move |ui| (compose.borrow_mut())(ui))
    }
}
