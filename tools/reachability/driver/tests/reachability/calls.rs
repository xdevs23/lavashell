// SPDX-License-Identifier: GPL-3.0-only
use crate::workspace::{Crate, Failure, Report, report_of, unreachable};

const fn calling_root(source: &'static str) -> Crate {
    Crate::public_library("root", &["internal"], source)
}

#[test]
fn a_closure_reaches_what_it_calls() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub fn through_closure() -> u32 {
    let call = || from_closure();
    call()
}
fn from_closure() -> u32 { 1 }
pub fn uncalled() -> u32 { 2 }
",
    );
    let report = report_of(&[
        calling_root("pub fn run() -> u32 { internal::through_closure() }\n"),
        INTERNAL,
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![unreachable(
            &INTERNAL.at("pub fn uncalled", "pub fn")?,
            "internal::uncalled",
        )])
    );
    Ok(())
}

#[test]
fn a_virtual_call_reaches_the_method_of_each_type_unsized_to_its_trait() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub trait Shape {
    fn area(&self) -> u32;
    fn name(&self) -> u32;
}
pub struct Square;
impl Shape for Square {
    fn area(&self) -> u32 { area_of_square() }
    fn name(&self) -> u32 { 2 }
}
fn area_of_square() -> u32 { 4 }
pub fn through_dyn() -> u32 {
    let shape: &dyn Shape = &Square;
    shape.area()
}
",
    );
    let report = report_of(&[
        calling_root("pub fn run() -> u32 { internal::through_dyn() }\n"),
        INTERNAL,
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![unreachable(
            &INTERNAL.at("fn name(&self) -> u32 { 2 }", "fn")?,
            "<internal::Square as internal::Shape>::name",
        )])
    );
    Ok(())
}

#[test]
fn dropping_a_value_reaches_its_destructor() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub struct Guard;
impl Drop for Guard {
    fn drop(&mut self) { dropped() }
}
fn dropped() {}
pub struct Idle;
impl Drop for Idle {
    fn drop(&mut self) { idled() }
}
fn idled() {}
pub fn guarded() -> u32 {
    let guard = Guard;
    drop(guard);
    0
}
",
    );
    let report = report_of(&[
        calling_root("pub fn run() -> u32 { internal::guarded() }\n"),
        INTERNAL,
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![
            unreachable(
                &INTERNAL.at("idled() }", "fn")?,
                "<internal::Idle as core::ops::drop::Drop>::drop",
            ),
            unreachable(&INTERNAL.at("fn idled", "fn")?, "internal::idled"),
        ])
    );
    Ok(())
}

#[test]
fn a_generic_call_reaches_the_implementation_for_its_type_argument() -> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &[],
        "pub trait Paint { fn paint(&self) -> u32; }
pub struct Brush;
impl Paint for Brush { fn paint(&self) -> u32 { painted_by_brush() } }
fn painted_by_brush() -> u32 { 3 }
pub struct Unused;
impl Paint for Unused { fn paint(&self) -> u32 { 9 } }
pub fn through_generic<T: Paint>(value: &T) -> u32 { value.paint() }
",
    );
    let report = report_of(&[
        calling_root("pub fn run() -> u32 { internal::through_generic(&internal::Brush) }\n"),
        INTERNAL,
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![unreachable(
            &INTERNAL.at("impl Paint for Unused", "fn")?,
            "<internal::Unused as internal::Paint>::paint",
        )])
    );
    Ok(())
}

#[test]
fn a_bound_on_a_workspace_generic_reaches_the_bounds_of_the_foreign_implementation_it_selects()
-> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &["engine"],
        "pub struct State;
impl engine::Handler for State {
    fn handle(&self) -> u32 { handled() }
}
fn handled() -> u32 { 1 }
pub struct Idle;
impl engine::Handler for Idle {
    fn handle(&self) -> u32 { 2 }
}
pub fn forward<D>(state: &D) -> u32
where
    engine::Engine: engine::Dispatch<D>,
{
    <engine::Engine as engine::Dispatch<D>>::dispatch(state)
}
pub fn run() -> u32 { forward(&State) }
",
    );
    let report = report_of(&[
        calling_root("pub fn run() -> u32 { internal::run() }\n"),
        INTERNAL,
        Crate::foreign_library(
            "engine",
            "pub trait Handler { fn handle(&self) -> u32; }
pub trait Dispatch<D> { fn dispatch(state: &D) -> u32; }
pub struct Engine;
impl<D: Handler> Dispatch<D> for Engine {
    fn dispatch(state: &D) -> u32 { state.handle() }
}
",
        ),
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![unreachable(
            &INTERNAL.at("fn handle(&self) -> u32 { 2 }", "fn")?,
            "<internal::Idle as engine::Handler>::handle",
        )])
    );
    Ok(())
}

#[test]
fn a_trait_call_that_stays_generic_reaches_the_implementations_its_own_bounds_require()
-> Result<(), Failure> {
    const INTERNAL: Crate = Crate::library(
        "internal",
        &["decoding"],
        "struct Counter;
impl decoding::Visitor for Counter {
    fn visit(&self) -> u32 { visited() }
}
fn visited() -> u32 { 1 }
struct Ignored;
impl decoding::Visitor for Ignored {
    fn visit(&self) -> u32 { 2 }
}
pub fn load<S: decoding::Source>(source: &S) -> u32 { source.read(Counter) }
",
    );
    let report = report_of(&[
        Crate::public_library(
            "root",
            &["internal", "decoding"],
            "pub fn run() -> u32 { internal::load(&decoding::Bytes) }\n",
        ),
        INTERNAL,
        Crate::foreign_library(
            "decoding",
            "pub trait Visitor { fn visit(&self) -> u32; }
pub trait Source { fn read<V: Visitor>(&self, visitor: V) -> u32; }
pub struct Bytes;
impl Source for Bytes {
    fn read<V: Visitor>(&self, visitor: V) -> u32 { visitor.visit() }
}
",
        ),
    ])?;
    assert_eq!(
        report,
        Report::findings(vec![unreachable(
            &INTERNAL.at("fn visit(&self) -> u32 { 2 }", "fn")?,
            "<internal::Ignored as decoding::Visitor>::visit",
        )])
    );
    Ok(())
}
