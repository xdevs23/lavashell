// SPDX-License-Identifier: GPL-3.0-only
use super::*;

const MIDDLE_PADDING: Dp = Dp::new(10.0);
const INNER_SIZE: Size = Size::new(Dp::new(120.0), Dp::new(40.0));
const INNER_COLOR: Color = Color::rgb(0x00a0_3010);

struct Nested {
    views: Views,
    host: Host,
    middle_heard: State<Vec<Shortcut>>,
    inner_typed: State<String>,
}

impl Nested {
    fn composed() -> Result<Self, TestError> {
        let hosted = crate::test_host::closed_hosted_views();
        let inner_typed = State::new(String::new());
        let typing = inner_typed.clone();
        let inner = hosted.create(move |ui| {
            let field = Modifier::new()
                .size(INNER_SIZE.width, INNER_SIZE.height)
                .background(INNER_COLOR);
            text_field(ui, &typing, field);
        })?;
        let middle_heard = State::new(Vec::new());
        let hearing = middle_heard.clone();
        let middle = hosted.create(move |ui| {
            let keys = hearing.clone();
            let around = Modifier::new()
                .padding(MIDDLE_PADDING)
                .on_key(move |shortcut| {
                    keys.update(|heard| heard.push(shortcut));
                    false
                });
            let inner = inner.clone();
            ui.layout(Axis::Vertical, around, move |ui| {
                inner.graft(ui, INNER_SIZE, Modifier::new());
            });
        })?;
        let host = Host::grafting(Some(middle));
        let views = start_hosting(hosted, vec![host.window("host")])?;
        Ok(Self {
            views,
            host,
            middle_heard,
            inner_typed,
        })
    }
}

fn inner_box() -> Rect {
    let inset = PADDING + MIDDLE_PADDING;
    Rect::new(inset, inset, INNER_SIZE.width, INNER_SIZE.height)
}

#[test]
fn a_hosted_view_inside_a_hosted_view_is_built_where_the_middle_view_grafts_it() -> TestResult {
    let nested = Nested::composed()?;
    let fills = grafted_fills(&nested.views, window_surface()?, INNER_COLOR);
    assert_eq!(fills, [inner_box()]);
    Ok(())
}

#[test]
fn text_reaches_the_innermost_focused_view_and_its_unhandled_keys_bubble_to_the_host() -> TestResult
{
    let mut nested = Nested::composed()?;
    let surface = window_surface()?;
    let opened = text_input_requests(nested.views.step(press_at(surface, IN_GRAFT))?);
    assert!((opened.iter()).any(|request| request.session.is_some()));
    nested.views.play([commit(surface, "Z")])?;
    assert_eq!(nested.inner_typed.get(), "Z");
    nested.views.play(key_press(surface, Key::F11))?;
    assert_eq!(nested.middle_heard.get(), [Shortcut::key(Key::F11)]);
    assert_eq!(nested.host.heard.get(), [Shortcut::key(Key::F11)]);
    Ok(())
}

#[test]
fn dropping_the_middle_view_takes_the_inner_view_out_of_the_window_too() -> TestResult {
    let mut nested = Nested::composed()?;
    let surface = window_surface()?;
    drop(nested.host.guest.borrow_mut().take());
    assert_eq!(
        wanted_state(&nested.views, surface),
        Some(ViewState::Changed)
    );
    compose_until_built(&mut nested.views, 2)?;
    assert_eq!(grafted_leaves(&nested.views, surface), 0);
    Ok(())
}
