// SPDX-License-Identifier: GPL-3.0-only
use crate::Error;
use lavashell::prelude::*;
use lavashell_core::scene::SceneBuilder;
use lavashell_core::scene::tree::SceneSnapshot;
use lavashell_core::ui::{NodeTag, ViewTag};
use lavashell_core::view::frame_into;
use lavashell_example_support::ExampleFonts;
use lavashell_renderer::text::Shaper;
use lavashell_renderer::{SystemFonts, create_unregistered_fonts};
use lavashell_test_fixtures::press_and_release_at;
use std::{cell::RefCell, rc::Rc};

pub fn fonts() -> Result<Fonts, Error> {
    let system_fonts = SystemFonts::registered_in(&lavashell_test_platform::registered_store());
    let fonts = create_unregistered_fonts(system_fonts);
    ExampleFonts::locate()?
        .register(fonts)
        .map_err(Error::Fonts)
}

pub fn reject_failures(failures: impl IntoIterator<Item = ComponentFailure>) -> Result<(), Error> {
    let failures: Vec<_> = failures.into_iter().collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(Error::ComponentsFailed(failures))
    }
}

pub fn node<'a>(view: &'a View, role: &Role, name: &str) -> Result<&'a AccessibleNode, Error> {
    (view.accessibility().nodes.values())
        .find(|node| node.role == *role && node.name.as_deref() == Some(name))
        .ok_or_else(|| Error::MissingNode {
            role: role.clone(),
            name: name.to_owned(),
        })
}

#[derive(Clone)]
pub struct Shaping(Rc<RefCell<Shaper>>);

impl Shaping {
    pub fn new() -> Result<Self, Error> {
        let shaper = Shaper::new(&fonts()?);
        Ok(Self(Rc::new(RefCell::new(shaper.map_err(Error::Shaper)?))))
    }

    pub fn scene(&self, view: &mut View, viewport: Viewport) -> Result<SceneSnapshot, Error> {
        let needed_frame = view.needs_visual_frame();
        let mut builder = SceneBuilder::default();
        let framed = frame_into(
            view,
            viewport,
            &mut self.0.borrow_mut().opening(),
            &mut builder,
        );
        if needed_frame {
            view.invalidate();
        }
        reject_failures(framed.map_err(Error::Frame)?)?;
        Ok(builder.snapshot())
    }

    pub fn lay_out(&self, view: &mut View, viewport: Viewport) -> Result<(), Error> {
        self.scene(view, viewport).map(drop)
    }
}

pub fn control(view: &View, tag: impl ViewTag) -> Result<Rect, Error> {
    view.bounds_of(&tag)
        .ok_or_else(|| Error::MissingControl(NodeTag::new(tag)))
}

pub fn interaction(view: &View, tag: impl ViewTag) -> Result<InteractionState, Error> {
    view.interaction_state(&tag)
        .ok_or_else(|| Error::MissingControl(NodeTag::new(tag)))
}

pub fn press_and_release(view: &mut View, tag: impl ViewTag) -> Result<(), Error> {
    let at = control(view, tag)?.center();
    press_and_release_at(view, at);
    Ok(())
}

pub fn drag(view: &mut View, start: Point, end: Point) {
    view.input(InputEvent::Press(start));
    view.input(InputEvent::Move(end));
    view.input(InputEvent::Release(end));
}
