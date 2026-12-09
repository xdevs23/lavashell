// SPDX-License-Identifier: GPL-3.0-only
use super::*;

struct TwoWindows {
    views: Views,
    first: Host,
    second: Host,
    guest_typed: State<String>,
}

impl TwoWindows {
    fn composed() -> Result<Self, TestError> {
        let hosted = crate::test_host::closed_hosted_views();
        let guest_typed = State::new(String::new());
        let guest = hosted.create(guest_field(&guest_typed))?;
        let first = Host::grafting(Some(guest.clone()));
        let second = Host::grafting(Some(guest));
        let windows = vec![first.window("first"), second.window("second")];
        let views = start_hosting(hosted, windows)?;
        Ok(Self {
            views,
            first,
            second,
            guest_typed,
        })
    }
}

#[test]
fn a_hosted_view_grafted_by_two_windows_shows_and_listens_only_in_the_first() -> TestResult {
    let mut windows = TwoWindows::composed()?;
    let (first, second) = (surface_0()?, surface_1()?);
    assert_eq!(
        grafted_fills(&windows.views, first, GUEST_COLOR),
        [graft_box()]
    );
    assert_eq!(grafted_leaves(&windows.views, second), 0);
    let opened = text_input_requests(windows.views.step(press_at(second, IN_GRAFT))?);
    assert!((opened.iter()).all(|request| request.session.is_none()));
    windows.views.play([commit(second, "Z")])?;
    assert_eq!(windows.guest_typed.get(), "");
    assert_eq!(windows.second.typed.get(), "");
    Ok(())
}

#[test]
fn a_hosted_view_moves_to_the_other_window_once_the_first_lets_go_and_back_again() -> TestResult {
    let mut windows = TwoWindows::composed()?;
    let (first, second) = (surface_0()?, surface_1()?);
    windows.first.grafts.set(false);
    compose_until_built_on(&mut windows.views, first, 2)?;
    assert_eq!(grafted_leaves(&windows.views, first), 0);
    assert_eq!(
        wanted_state(&windows.views, second),
        Some(ViewState::Changed)
    );
    compose_until_built_on(&mut windows.views, second, 2)?;
    assert_eq!(
        grafted_fills(&windows.views, second, GUEST_COLOR),
        [graft_box()]
    );
    let opened = text_input_requests(windows.views.step(press_at(second, IN_GRAFT))?);
    assert!((opened.iter()).any(|request| request.surface == second && request.session.is_some()));
    windows.views.play([commit(second, "Z")])?;
    assert_eq!(windows.guest_typed.get(), "Z");
    windows.first.grafts.set(true);
    compose_until_built_on(&mut windows.views, first, 3)?;
    assert_eq!(grafted_leaves(&windows.views, first), 0);
    windows.second.grafts.set(false);
    compose_until_built_on(&mut windows.views, second, 3)?;
    compose_until_built_on(&mut windows.views, first, 4)?;
    assert_eq!(grafted_leaves(&windows.views, second), 0);
    assert_eq!(
        grafted_fills(&windows.views, first, GUEST_COLOR),
        [graft_box()]
    );
    Ok(())
}
