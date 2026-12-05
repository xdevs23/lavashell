// SPDX-License-Identifier: GPL-3.0-only
use super::facts::{compose, sized_window};
use super::frames::{composed, wanted_view_state};
use super::*;
use crate::scheduler::ViewState;
use lavashell_core::platform::{FONT_ROLES, FontRole, FontRoles, RoleFont};
use lavashell_core::prelude::Modifier;
use lavashell_core::scene::{FeatureTag, FontFeature, FontFeatures, TEXT_STYLE};

type Fonts = Rc<RefCell<Vec<[RoleFont; 2]>>>;

fn font_of(family: String, features: FontFeatures) -> RoleFont {
    RoleFont::new(family).features(features)
}

fn window_reading_body_and_precise_fonts(fonts: &Fonts) -> SurfaceSetup {
    let record = Rc::clone(fonts);
    let view = View::new(lavashell_test_fixtures::facts(), move |ui| {
        let body = ui.local(&TEXT_STYLE);
        let precise = body.clone().role(&ui.local(&FONT_ROLES), FontRole::Precise);
        ui.text("total", Modifier::new());
        record.borrow_mut().push([
            font_of(body.family, body.features),
            font_of(precise.family, precise.features),
        ]);
    });
    SurfaceSetup::Window(sized_window(), Box::new(view))
}

#[test]
fn reported_font_roles_restyle_an_open_window_in_the_frame_it_then_wants() -> TestResult {
    let fonts = Fonts::default();
    let mut views = composed(runtime_setup(vec![window_reading_body_and_precise_fonts(
        &fonts,
    )]))?;
    assert_eq!(wanted_view_state(&views)?, ViewState::Unchanged);
    let ledger = RoleFont::new("ledger").features([FontFeature::on(FeatureTag::SLASHED_ZERO)]);
    let reported = (FontRoles::default())
        .with(FontRole::Body, &RoleFont::new("reading"))
        .with(FontRole::Precise, &ledger);
    let report = LocalReport::value(&FONT_ROLES, reported.clone());
    views.play([PlatformEvent::Local(report)])?;
    assert_eq!(wanted_view_state(&views)?, ViewState::Changed);
    compose(&mut views, window_surface()?)?;
    let expected = [reported.get(FontRole::Body).clone(), ledger];
    assert_eq!(fonts.borrow().last(), Some(&expected));
    Ok(())
}
