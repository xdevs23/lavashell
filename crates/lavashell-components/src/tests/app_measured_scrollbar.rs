// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use std::cell::Cell;

const LINE: Dp = Dp::new(20.0);
const SCREEN: Viewport = Viewport::new(Size::new(Dp::new(90.0), Dp::new(100.0)), Density::ONE);

struct Scrollback {
    scroll: ScrollState,
    lengths: ScrollLengthsHandle,
    thumb: Rc<Cell<Dp>>,
    view: View,
}

impl Scrollback {
    fn new() -> Self {
        let (scroll, lengths) = ScrollState::measured_by_app(Axis::Vertical);
        let thumb = Rc::new(Cell::new(Dp::ZERO));
        let (rows, bar, composed) = (scroll.clone(), scroll.clone(), thumb.clone());
        let view = View::new(lavashell_test_fixtures::facts(), move |ui| {
            let (rows, bar, composed) = (rows.clone(), bar.clone(), composed.clone());
            ui.row(Modifier::new(), move |ui| {
                ui.stack(Modifier::new().size(80.dp(), 100.dp()), move |ui| {
                    visible_rows(ui, rows.offset());
                });
                ui.scrollbar(
                    bar,
                    Modifier::new().accessible_name("Scrollback"),
                    move |ui, bar| {
                        composed.set(bar.thumb_length(100.dp()));
                        ui.spacer(10.dp(), 100.dp(), Modifier::new());
                        ui.spacer(10.dp(), bar.thumb_length(100.dp()), bar.follow(100.dp()));
                    },
                );
            });
        });
        Self {
            scroll,
            lengths,
            thumb,
            view,
        }
    }

    fn hold(&mut self, rows: u32) -> Result<(), TestError> {
        self.lengths.set(ScrollLengths {
            viewport: NonNegativeDp::try_new(100.dp())?,
            content: NonNegativeDp::try_new(LINE * f64::from(rows))?,
            line: NonNegativeDp::try_new(LINE)?,
        })?;
        Ok(render(&mut self.view, SCREEN, &mut HalfEmMetrics)?)
    }

    fn drag(&mut self, from: Dp, to: Dp) -> Result<(), TestError> {
        self.view
            .input(InputEvent::Press(Point::new(85.dp(), from)));
        self.view.input(InputEvent::Move(Point::new(85.dp(), to)));
        self.view
            .input(InputEvent::Release(Point::new(85.dp(), to)));
        Ok(render(&mut self.view, SCREEN, &mut HalfEmMetrics)?)
    }

    fn first_row(&self) -> Option<u32> {
        (0..100).find(|row| self.view.bounds_of(row).is_some())
    }
}

fn visible_rows(ui: &mut Ui, offset: Dp) {
    let shown = |row: &u32| {
        let top = LINE * f64::from(*row) - offset;
        top > -LINE && top < 100.dp()
    };
    ui.column(Modifier::new(), |ui| {
        for row in (0..100).filter(shown) {
            ui.spacer(80.dp(), LINE, Modifier::new().tag(row));
        }
    });
}

#[test]
fn the_thumb_of_app_measured_content_shows_the_visible_share_as_the_content_grows()
-> Result<(), TestError> {
    let mut scrollback = Scrollback::new();
    scrollback.hold(20)?;
    assert_eq!(scrollback.thumb.get(), 25.dp(), "100 of 400 dp are visible");
    scrollback.hold(50)?;
    assert_eq!(
        scrollback.thumb.get(),
        10.dp(),
        "100 of 1000 dp are visible"
    );
    scrollback.hold(3)?;
    assert_eq!(scrollback.thumb.get(), 100.dp(), "all 60 dp are visible");
    Ok(())
}

#[test]
fn dragging_the_thumb_of_app_measured_content_scrolls_the_rows_the_app_shows()
-> Result<(), TestError> {
    let mut scrollback = Scrollback::new();
    scrollback.hold(20)?;
    assert_eq!(scrollback.first_row(), Some(0));
    scrollback.drag(10.dp(), 85.dp())?;
    assert_eq!(
        scrollback.scroll.offset(),
        300.dp(),
        "the thumb grabbed 10 dp into it travels 75 dp to the end of the track"
    );
    assert_eq!(scrollback.first_row(), Some(15));
    scrollback.drag(50.dp(), 50.dp())?;
    assert_eq!(
        scrollback.scroll.offset(),
        150.dp(),
        "a press on the track centers the thumb of 25 dp on the pointer"
    );
    assert_eq!(scrollback.first_row(), Some(7));
    Ok(())
}

#[test]
fn growing_scrollback_keeps_the_offset_and_moves_the_end_of_the_thumb_track()
-> Result<(), TestError> {
    let mut scrollback = Scrollback::new();
    scrollback.hold(20)?;
    scrollback.drag(10.dp(), 85.dp())?;
    scrollback.hold(50)?;
    assert_eq!(scrollback.scroll.offset(), 300.dp());
    scrollback.drag(36.dp(), 81.dp())?;
    assert_eq!(
        scrollback.scroll.offset(),
        750.dp(),
        "the thumb of 10 dp starts at 30 dp, and 45 of its 90 dp of travel cover 450 dp"
    );
    scrollback.hold(10)?;
    assert_eq!(scrollback.scroll.offset(), 100.dp());
    assert_eq!(scrollback.first_row(), Some(5));
    Ok(())
}

#[test]
fn assistive_requests_on_a_scrollbar_of_app_measured_content_move_its_offset()
-> Result<(), TestError> {
    let mut scrollback = Scrollback::new();
    scrollback.hold(20)?;
    let node = named(&scrollback.view, "Scrollback")?;
    let id = node.id;
    assert_eq!(node.role, Role::ScrollBar);
    assert_eq!(
        node.range,
        Some(RangeInfo {
            min: 0.0,
            max: 300.0,
            step: Some(20.0),
        })
    );
    assert_eq!(node.value, Some(AccessibleValue::Number(0.0)));
    assert_eq!(
        act(&mut scrollback.view, id, AccessibilityAction::Focus),
        PERFORMED
    );
    key(&mut scrollback.view, Key::Down);
    assert_eq!(scrollback.scroll.offset(), LINE);
    key(&mut scrollback.view, Key::PageDown);
    assert_eq!(
        scrollback.scroll.offset(),
        100.dp(),
        "a page is 80 dp past a line"
    );
    assert_eq!(
        act(&mut scrollback.view, id, AccessibilityAction::Increment),
        PERFORMED
    );
    assert_eq!(scrollback.scroll.offset(), 120.dp());
    assert_eq!(
        act(
            &mut scrollback.view,
            id,
            AccessibilityAction::SetValue(AccessibleValue::Number(9999.0))
        ),
        PERFORMED
    );
    assert_eq!(scrollback.scroll.offset(), 300.dp());
    scrollback.hold(50)?;
    let node = named(&scrollback.view, "Scrollback")?;
    assert_eq!(node.range.map(|range| range.max), Some(900.0));
    assert_eq!(node.value, Some(AccessibleValue::Number(300.0)));
    Ok(())
}
