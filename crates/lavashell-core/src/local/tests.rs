// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::geometry::{Size, Viewport};
use crate::platform::fixture::facts;
use crate::platform::{COLOR_SCHEME, ColorScheme, LOCALES};
use crate::scene::TextStyle;
use crate::test_error::{TestError, TestResult};
use crate::units::{Density, Dp, DpExt};
use crate::view::test_scene::{Scene, advance_with};
use crate::view::{TextMeasurer, View};
use icu_locale_core::langid;

static GREETING: HostLocal<&str> = HostLocal::new(|| "hello");
static PROBE: Local<Option<Rc<()>>> = Local::new(|| None);
static SCHEME_INK: Local<&str> =
    Local::following(|locals| locals.get(&COLOR_SCHEME).select("dark ink", "light ink"));

const WINDOW: Viewport = Viewport::new(Size::new(Dp::new(100.0), Dp::new(100.0)), Density::ONE);

struct NoText;

impl TextMeasurer for NoText {
    fn measure(&mut self, _: &str, style: &TextStyle<Dp>, _: Dp) -> Size {
        Size::new(0.dp(), style.size)
    }
}

struct Reading<T> {
    view: View,
    scene: Scene,
    seen: Rc<RefCell<Vec<T>>>,
}

fn reading<T: Clone + PartialEq + 'static>(
    platform: PlatformFacts,
    local: &'static Local<T>,
) -> Reading<T> {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&seen);
    Reading {
        view: View::new(platform, move |ui| {
            record.borrow_mut().push(ui.local(local));
        }),
        scene: Scene::default(),
        seen,
    }
}

impl<T> Reading<T> {
    fn frame(&mut self) -> Result<Vec<T>, TestError> {
        advance_with(&mut self.scene, &mut self.view, WINDOW, &mut NoText)?;
        Ok(self.seen.take())
    }
}

#[test]
fn a_local_no_host_reported_keeps_its_fallback() -> TestResult {
    let mut greeting = reading(facts(), &GREETING);
    let mut scheme = reading(facts(), &COLOR_SCHEME);
    LocalReport::value(&COLOR_SCHEME, ColorScheme::Light).provide_to(&greeting.view);
    LocalReport::value(&GREETING, "hi").provide_to(&scheme.view);
    assert_eq!(greeting.frame()?, ["hello"]);
    assert_eq!(scheme.frame()?, [facts().color_scheme]);
    Ok(())
}

#[test]
fn a_withdrawn_local_returns_to_the_fact_the_view_was_given() -> TestResult {
    let mut scheme = reading(facts(), &COLOR_SCHEME);
    assert_eq!(scheme.frame()?, [ColorScheme::Dark]);
    LocalReport::value(&COLOR_SCHEME, ColorScheme::Light).provide_to(&scheme.view);
    assert_eq!(scheme.frame()?, [ColorScheme::Light]);
    LocalReport::withdrawn(&COLOR_SCHEME).provide_to(&scheme.view);
    assert_eq!(scheme.frame()?, [ColorScheme::Dark]);
    Ok(())
}

#[test]
fn a_withdrawn_local_returns_to_its_declared_default() -> TestResult {
    let mut greeting = reading(facts(), &GREETING);
    LocalReport::value(&GREETING, "hi").provide_to(&greeting.view);
    assert_eq!(greeting.frame()?, ["hi"]);
    LocalReport::withdrawn(&GREETING).provide_to(&greeting.view);
    assert_eq!(greeting.frame()?, ["hello"]);
    Ok(())
}

#[test]
fn a_report_of_an_empty_locale_list_is_a_withdrawal() -> TestResult {
    let empty = LocalReport::value(&LOCALES, Vec::new());
    let mut locales = reading(facts(), &LOCALES);
    LocalReport::value(&LOCALES, vec![langid!("de")]).provide_to(&locales.view);
    assert_eq!(locales.frame()?, [vec![langid!("de")]]);
    empty.provide_to(&locales.view);
    assert_eq!(locales.frame()?, [facts().locales]);
    locales.view.provide_platform(PlatformFacts {
        locales: vec![langid!("fr")],
        ..facts()
    });
    assert_eq!(locales.frame()?, [vec![langid!("fr")]]);
    Ok(())
}

#[test]
fn a_report_carries_the_key_of_its_local_whether_it_holds_a_value_or_withdraws_it() {
    let greeting = LocalReport::value(&GREETING, "hi");
    assert_eq!(LocalReport::withdrawn(&GREETING).key(), GREETING.key());
    assert_eq!(greeting.key(), GREETING.key());
    assert_ne!(greeting.key(), COLOR_SCHEME.key());
}

#[test]
fn a_following_local_follows_the_reported_color_scheme_and_the_facts_once_withdrawn() -> TestResult
{
    let mut ink = reading(facts(), &SCHEME_INK);
    assert_eq!(ink.frame()?, ["dark ink"]);
    LocalReport::value(&COLOR_SCHEME, ColorScheme::Light).provide_to(&ink.view);
    assert_eq!(ink.frame()?, ["light ink"]);
    LocalReport::withdrawn(&COLOR_SCHEME).provide_to(&ink.view);
    assert_eq!(ink.frame()?, ["dark ink"]);
    ink.view.provide_platform(PlatformFacts {
        color_scheme: ColorScheme::Light,
        ..facts()
    });
    assert_eq!(ink.frame()?, ["light ink"]);
    Ok(())
}

#[test]
fn host_reports_leave_the_facts_of_the_view_as_they_were() {
    let view = View::new(facts(), |_| {});
    LocalReport::value(&COLOR_SCHEME, ColorScheme::Light).provide_to(&view);
    assert_eq!(view.platform(), facts());
}

#[test]
fn a_view_that_read_a_following_local_frees_its_roots_once_dropped() -> TestResult {
    let mut ink = reading(facts(), &SCHEME_INK);
    assert_eq!(ink.frame()?, ["dark ink"]);
    let probe = Rc::new(());
    ink.view.provide(&PROBE, Some(Rc::clone(&probe)));
    let provided = Rc::downgrade(&probe);
    drop(probe);
    assert!(provided.upgrade().is_some());
    drop(ink);
    assert!(provided.upgrade().is_none());
    Ok(())
}
