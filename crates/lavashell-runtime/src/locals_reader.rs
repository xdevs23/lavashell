// SPDX-License-Identifier: GPL-3.0-only
use crate::test_error::{TestError, TestResult};
use lavashell_core::geometry::Viewport;
use lavashell_core::platform::PlatformFacts;
use lavashell_core::ui::Ui;
use lavashell_core::view::View;
use lavashell_core::view::frame_into;
use lavashell_test_fixtures::{NoText, RecordedScene, WithoutFailures};
use std::{cell::RefCell, rc::Rc};

pub(crate) struct LocalsReader<T> {
    read: Rc<RefCell<Option<T>>>,
}

impl<T: Clone + 'static> LocalsReader<T> {
    pub fn view(platform: PlatformFacts, read: impl Fn(&Ui) -> T + 'static) -> (View, Self) {
        let values = Rc::new(RefCell::new(None));
        let record = Rc::clone(&values);
        let view = View::new(platform, move |ui| *record.borrow_mut() = Some(read(ui)));
        (view, Self { read: values })
    }

    pub fn read(&self, view: &mut View) -> TestResult<T> {
        let mut scene = RecordedScene::default();
        (frame_into(view, Viewport::default(), &mut NoText, &mut scene)).without_failures()?;
        (self.read.borrow().clone()).ok_or(TestError::Missing("a composition of the view"))
    }
}
