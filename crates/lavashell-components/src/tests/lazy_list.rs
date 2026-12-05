// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::numbers::count_f64;
use lavashell_core::view::{Proposal, measure_size_that_fits};
use lavashell_enum_values::enum_with_values;
use lavashell_test_fixtures::finger_at_millis;
use std::cell::Cell;
use std::collections::BTreeSet;

const WINDOW: Viewport = Viewport::new(Size::new(Dp::new(500.0), Dp::new(400.0)), Density::ONE);
const ROW: PositiveDp = constant!(PositiveDp::try_new(Dp::new(40.0)));
const GAP: NonNegativeDp = constant!(NonNegativeDp::try_new(Dp::new(10.0)));

type ItemHeight = fn(&LazyItem<usize>) -> Dp;

fn placed_height(item: &LazyItem<usize>) -> Dp {
    item.size.height
}

fn varied_height(item: &LazyItem<usize>) -> Dp {
    height_of(item.index)
}

fn height_of(index: usize) -> Dp {
    24.dp() + repeat_n(12.dp(), index % 5).sum::<Dp>()
}

fn list() -> (LazyLayout, ItemHeight) {
    (LazyLayout::list(ROW).gap(GAP), placed_height)
}

fn grid() -> (LazyLayout, ItemHeight) {
    let layout = LazyLayout::grid(
        constant!(PositiveDp::try_new(Dp::new(100.0))),
        constant!(PositiveDp::try_new(Dp::new(150.0))),
    );
    (layout.gap(GAP), placed_height)
}

fn measured() -> (LazyLayout, ItemHeight) {
    (LazyLayout::measured().gap(GAP), varied_height)
}

fn layouts() -> [(LazyLayout, ItemHeight); 3] {
    [list(), grid(), measured()]
}

fn thousand_items(
    list: &LazyList<usize>,
    layout: (LazyLayout, ItemHeight),
    composed: &Rc<RefCell<BTreeSet<usize>>>,
) -> View {
    counted_items(list, layout, composed, &State::new(1000))
}

fn counted_items(
    list: &LazyList<usize>,
    (layout, height): (LazyLayout, ItemHeight),
    composed: &Rc<RefCell<BTreeSet<usize>>>,
    count: &State<usize>,
) -> View {
    let (list, composed, count) = (list.clone(), composed.clone(), count.clone());
    View::new(lavashell_test_fixtures::facts(), move |ui| {
        composed.borrow_mut().clear();
        let composed = composed.clone();
        ui.lazy_list(
            &list,
            layout,
            LazyItems::rows(count.get(), |index| index),
            Modifier::new().fill_max_width().fill_max_height(),
            move |ui, item| {
                assert!(composed.borrow_mut().insert(item.index));
                ui.spacer(
                    item.size.width,
                    height(&item),
                    Modifier::new().tag(item.key),
                );
            },
        );
    })
}

struct ShownView {
    view: View,
    scene: RecordedScene,
    ms: u64,
}

impl ShownView {
    fn settled(view: View) -> Result<Self, TestError> {
        let mut shown = Self {
            view,
            scene: RecordedScene::default(),
            ms: 0,
        };
        shown.settle()?;
        Ok(shown)
    }

    fn frame(&mut self) -> Result<(), TestError> {
        self.ms += 10;
        frame_at(&mut self.view, &mut self.scene, WINDOW, self.ms)?;
        Ok(())
    }

    fn settle(&mut self) -> Result<(), TestError> {
        self.frame()?;
        while self.view.needs_frame() {
            self.frame()?;
        }
        Ok(())
    }

    fn swipe_up(&mut self, rise_per_frame: Dp) -> Result<(), TestError> {
        let finger = TouchId { seat: 0, point: 1 };
        let mut at = Point::new(250.dp(), 300.dp());
        let down = finger_at_millis(finger, at, self.ms);
        self.view.input(InputEvent::TouchDown(down));
        for _ in 0..8 {
            at = at.offset(Dp::ZERO, -rise_per_frame);
            let moved = finger_at_millis(finger, at, self.ms + 10);
            self.view.input(InputEvent::TouchMove(moved));
            self.frame()?;
        }
        let up = finger_at_millis(finger, at, self.ms);
        self.view.input(InputEvent::TouchUp(up));
        Ok(())
    }

    fn bounds_in_window(&self, index: usize) -> Result<Rect, TestError> {
        let bounds = composed_bounds(&self.view, &index)?;
        assert!(
            bounds.y >= Dp::ZERO && bounds.bottom_right().y <= WINDOW.size.height,
            "item {index} at {bounds:?} is outside the window"
        );
        Ok(bounds)
    }
}

#[test]
fn a_thousand_items_compose_only_the_items_in_view_and_their_overscan() -> Result<(), TestError> {
    for (layout, height) in layouts() {
        let list = LazyList::new();
        let composed = Rc::default();
        let mut shown = ShownView::settled(thousand_items(&list, (layout, height), &composed))?;
        let at_rest = composed.borrow().len();
        assert!((8..=20).contains(&at_rest), "{layout:?} composed {at_rest}");
        list.scroll.scroll_by(90.dp());
        shown.settle()?;
        let moved = composed.borrow().clone();
        assert!(
            (8..=20).contains(&moved.len()),
            "{layout:?} composed {moved:?}"
        );
        assert_eq!(list.stats().items, 1000);
        assert!(list.stats().holders <= 20, "{layout:?}: {:?}", list.stats());
        let indices: Vec<_> = moved.iter().copied().collect();
        let first = indices[0];
        assert_eq!(
            indices,
            Vec::from_iter(first..first + indices.len()),
            "{layout:?} composes one run of items"
        );
    }
    Ok(())
}

#[test]
fn a_fling_composes_the_items_it_reaches_and_recycles_the_items_it_leaves() -> Result<(), TestError>
{
    for (layout, height) in layouts() {
        let list = LazyList::new();
        let composed = Rc::default();
        let mut shown = ShownView::settled(thousand_items(&list, (layout, height), &composed))?;
        let created = list.stats().created;
        shown.swipe_up(30.dp())?;
        while shown.view.needs_frame() {
            shown.frame()?;
            assert!(
                list.stats().holders <= 3 * 20,
                "{layout:?} at {} ms",
                shown.ms
            );
        }
        let offset = list.scroll.offset();
        assert!(offset > 240.dp(), "{layout:?} flung to {offset:?}");
        let after = composed.borrow().clone();
        assert!(!after.contains(&0), "{layout:?} recycled the first item");
        assert!(
            list.stats().rebound > 0,
            "{layout:?} rebinds holders: {:?}",
            list.stats()
        );
        assert!(list.stats().created < created + 20, "{layout:?}");
        let first = after
            .first()
            .copied()
            .ok_or(TestError::NothingRecorded("item"))?;
        let bounds = composed_bounds(&shown.view, &first)?;
        assert!(
            bounds.y <= Dp::ZERO,
            "{layout:?} covers the top at {bounds:?}"
        );
        let final_item = after
            .last()
            .copied()
            .ok_or(TestError::NothingRecorded("item"))?;
        let bounds = composed_bounds(&shown.view, &final_item)?;
        assert!(
            bounds.bottom_right().y >= WINDOW.size.height,
            "{layout:?} covers the bottom at {bounds:?}"
        );
    }
    Ok(())
}

#[test]
fn reveal_and_a_jump_to_the_end_bring_the_item_into_view_in_every_layout() -> Result<(), TestError>
{
    for (layout, height) in layouts() {
        let list = LazyList::new();
        let composed = Rc::default();
        let mut shown = ShownView::settled(thousand_items(&list, (layout, height), &composed))?;
        list.reveal(700);
        shown.settle()?;
        let revealed = shown.bounds_in_window(700)?;
        assert_eq!(revealed.bottom_right().y, WINDOW.size.height, "{layout:?}");
        list.reveal(3);
        shown.settle()?;
        assert_eq!(shown.bounds_in_window(3)?.y, Dp::ZERO, "{layout:?}");
        assert!(!list.at_end());
        list.jump_to_end();
        shown.settle()?;
        assert!(list.at_end(), "{layout:?}");
        assert_eq!(
            shown.bounds_in_window(999)?.bottom_right().y,
            WINDOW.size.height,
            "{layout:?}"
        );
    }
    Ok(())
}

#[test]
fn an_item_appended_and_revealed_in_one_handler_comes_into_view_in_every_layout()
-> Result<(), TestError> {
    for (layout, height) in layouts() {
        let list = LazyList::new();
        let count = State::new(1000);
        let view = counted_items(&list, (layout, height), &Rc::default(), &count);
        let mut shown = ShownView::settled(view)?;
        count.set(1001);
        list.reveal(1000);
        shown.settle()?;
        let revealed = shown.bounds_in_window(1000)?;
        assert_eq!(revealed.bottom_right().y, WINDOW.size.height, "{layout:?}");
    }
    Ok(())
}

#[test]
fn a_reveal_asked_before_the_first_frame_brings_the_item_into_view_once_the_items_exist()
-> Result<(), TestError> {
    for (layout, height) in layouts() {
        let list = LazyList::new();
        list.reveal(700);
        let shown = ShownView::settled(thousand_items(&list, (layout, height), &Rc::default()))?;
        let revealed = shown.bounds_in_window(700)?;
        assert_eq!(revealed.bottom_right().y, WINDOW.size.height, "{layout:?}");
    }
    Ok(())
}

#[test]
fn a_reveal_of_an_item_the_list_does_not_have_is_dropped_and_the_list_stays_shown()
-> Result<(), TestError> {
    for (layout, height) in layouts() {
        let (list, count) = (LazyList::new(), State::new(1000));
        list.reveal(700);
        count.set(500);
        let view = counted_items(&list, (layout, height), &Rc::default(), &count);
        let mut shown = ShownView::settled(view)?;
        assert_eq!(shown.bounds_in_window(0)?.y, Dp::ZERO, "{layout:?}");
        list.reveal(500);
        shown.settle()?;
        assert_eq!(shown.bounds_in_window(0)?.y, Dp::ZERO, "{layout:?}");
        list.reveal(450);
        count.set(450);
        shown.settle()?;
        assert_eq!(shown.bounds_in_window(0)?.y, Dp::ZERO, "{layout:?}");
        assert_eq!(list.scroll.offset(), Dp::ZERO, "{layout:?}");
        list.reveal(449);
        shown.settle()?;
        let revealed = shown.bounds_in_window(449)?;
        assert_eq!(revealed.bottom_right().y, WINDOW.size.height, "{layout:?}");
    }
    Ok(())
}

#[test]
fn a_short_list_of_rows_whose_last_row_grows_past_the_viewport_stays_at_its_end()
-> Result<(), TestError> {
    let list = LazyList::new();
    let heights = State::new([100.dp(), 100.dp()]);
    let (state, measured) = (list.clone(), heights.clone());
    let mut shown = ShownView::settled(View::new(lavashell_test_fixtures::facts(), move |ui| {
        let measured = measured.clone();
        ui.lazy_list(
            &state,
            LazyLayout::measured(),
            LazyItems::rows(2, |index| index),
            Modifier::new().fill_max_width().fill_max_height(),
            move |ui, item| {
                let height = measured.get()[item.index];
                ui.spacer(item.size.width, height, Modifier::new().tag(item.key));
            },
        );
    }))?;
    assert_eq!(list.scroll.offset(), Dp::ZERO);
    assert!(list.at_end());
    heights.set([100.dp(), 600.dp()]);
    shown.settle()?;
    assert!(list.at_end());
    assert_eq!(list.scroll.offset(), 300.dp());
    let last_row = composed_bounds(&shown.view, &1_usize)?;
    assert_eq!(last_row.bottom_right().y, WINDOW.size.height);
    Ok(())
}

#[test]
fn measured_items_take_their_own_heights_and_the_gap_between_them() -> Result<(), TestError> {
    let list = LazyList::new();
    let composed = Rc::default();
    let shown = ShownView::settled(thousand_items(&list, measured(), &composed))?;
    let mut top = Dp::ZERO;
    for index in 0..6 {
        let bounds = composed_bounds(&shown.view, &index)?;
        assert_eq!((bounds.y, bounds.height), (top, height_of(index)));
        top += height_of(index) + GAP.get();
    }
    Ok(())
}

#[test]
fn a_grid_places_its_items_in_rows_of_columns_split_by_the_gap() -> Result<(), TestError> {
    let list = LazyList::new();
    let composed = Rc::default();
    let shown = ShownView::settled(thousand_items(&list, grid(), &composed))?;
    let width = (500.dp() - GAP.get() * 2.0) / 3.0;
    for index in 0..6 {
        let bounds = composed_bounds(&shown.view, &index)?;
        let (row, column) = (index / 3, index % 3);
        assert_eq!(bounds.x, (width + GAP.get()) * count_f64(column)?);
        assert_eq!(bounds.y, 110.dp() * count_f64(row)?);
        assert_eq!(bounds.size(), Size::new(width, 100.dp()));
    }
    Ok(())
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum Section {
        Header,
        Albums,
        Artists,
        Footer,
    }

    const ALL;
}

fn section_height(section: Section) -> Dp {
    match section {
        Section::Header => 60.dp(),
        Section::Albums => 300.dp(),
        Section::Artists => 500.dp(),
        Section::Footer => 30.dp(),
    }
}

fn sections(list: &LazyList<Section>, composed: &Rc<RefCell<BTreeSet<usize>>>) -> View {
    let (list, composed) = (list.clone(), composed.clone());
    View::new(lavashell_test_fixtures::facts(), move |ui| {
        composed.borrow_mut().clear();
        let composed = composed.clone();
        ui.lazy_list(
            &list,
            LazyLayout::measured().gap(GAP),
            LazyItems::sections(&Section::ALL),
            Modifier::new().fill_max_width().fill_max_height(),
            move |ui, item| {
                assert!(composed.borrow_mut().insert(item.index));
                let section = Modifier::new()
                    .tag(item.key)
                    .size(item.size.width, section_height(item.key));
                ui.button(
                    section,
                    || {},
                    |ui| {
                        ui.text(format!("{:?}", item.key), Modifier::new());
                    },
                );
            },
        );
    })
}

#[test]
fn sections_of_their_own_heights_stack_with_the_gap_and_compose_only_in_view()
-> Result<(), TestError> {
    let list = LazyList::new();
    let composed = Rc::default();
    let mut shown = ShownView::settled(sections(&list, &composed))?;
    assert_eq!(*composed.borrow(), BTreeSet::from([0, 1, 2]));
    let mut top = Dp::ZERO;
    for section in &Section::ALL[..3] {
        let bounds = composed_bounds(&shown.view, section)?;
        assert_eq!((bounds.y, bounds.height), (top, section_height(*section)));
        top += section_height(*section) + GAP.get();
    }
    list.jump_to_end();
    shown.settle()?;
    assert!(list.at_end());
    assert_eq!(
        composed_bounds(&shown.view, &Section::Footer)?
            .bottom_right()
            .y,
        WINDOW.size.height
    );
    assert_eq!(
        list.scroll.content().height,
        Section::ALL.iter().copied().map(section_height).sum::<Dp>() + GAP.get() * 3.0
    );
    Ok(())
}

#[test]
fn two_hundred_sections_in_a_container_of_fixed_size_compose_only_the_sections_in_view()
-> Result<(), TestError> {
    let list = LazyList::new();
    let composed = Rc::new(RefCell::new(BTreeSet::new()));
    let (state, log) = (list.clone(), composed.clone());
    let keys: Vec<usize> = (0..200).collect();
    let mut view = View::new(lavashell_test_fixtures::facts(), move |ui| {
        let log = log.clone();
        ui.lazy_list(
            &state,
            LazyLayout::measured(),
            LazyItems::sections(&keys),
            Modifier::new().size(300.dp(), 100.dp()),
            move |ui, item| {
                log.borrow_mut().extend([item.index]);
                ui.spacer(item.size.width, 50.dp(), Modifier::new());
            },
        );
    });
    frame_at(&mut view, &mut RecordedScene::default(), WINDOW, 10)?;
    let first_frame = composed.borrow().len();
    assert!(first_frame < 20, "composed {first_frame} of 200 sections");
    Ok(())
}

#[test]
fn sections_are_one_scroll_view_without_list_items() -> Result<(), TestError> {
    let list = LazyList::new();
    let shown = ShownView::settled(sections(&list, &Rc::default()))?;
    let nodes = &shown.view.accessibility().nodes;
    let scroll_views: Vec<_> = (nodes.values())
        .filter(|node| node.role == Role::ScrollView)
        .collect();
    assert_eq!(scroll_views.len(), 1);
    assert!(
        (nodes.values()).all(|node| !matches!(node.role, Role::List | Role::ListItem)),
        "sections are not a collection"
    );
    assert!(named(&shown.view, "Albums").is_ok());
    Ok(())
}

#[test]
fn tab_moves_focus_from_the_scroll_view_through_the_shown_sections_and_scrolling_keeps_it()
-> Result<(), TestError> {
    let list = LazyList::new();
    let mut shown = ShownView::settled(sections(&list, &Rc::default()))?;
    let button = |view: &View, name: &str| named(view, name).map(|node| node.id);
    let focused_role = |view: &View| {
        let focus = view.focus().ok_or(TestError::NothingRecorded("focus"))?;
        Ok::<_, TestError>(view.accessibility().nodes[&focus].role.clone())
    };
    key(&mut shown.view, Key::Tab);
    assert_eq!(focused_role(&shown.view)?, Role::ScrollView);
    key(&mut shown.view, Key::Tab);
    assert_eq!(shown.view.focus(), Some(button(&shown.view, "Header")?));
    key(&mut shown.view, Key::Tab);
    let albums = button(&shown.view, "Albums")?;
    assert_eq!(shown.view.focus(), Some(albums));
    list.scroll.scroll_by(100.dp());
    shown.settle()?;
    assert_eq!(shown.view.focus(), Some(albums));
    assert_eq!(button(&shown.view, "Albums")?, albums);
    Ok(())
}

#[test]
fn a_measure_action_of_the_caller_leaves_a_measured_list_following_its_end() -> Result<(), TestError>
{
    let list = LazyList::new();
    let taller = State::new(false);
    let measured = Rc::new(Cell::new(Size::default()));
    let (state, taller_flag, reported) = (list.clone(), taller.clone(), measured.clone());
    let mut shown = ShownView::settled(View::new(lavashell_test_fixtures::facts(), move |ui| {
        let (taller_flag, reported) = (taller_flag.clone(), reported.clone());
        ui.lazy_list(
            &state,
            LazyLayout::measured(),
            LazyItems::rows(20, |index| index),
            Modifier::new()
                .fill_max_width()
                .fill_max_height()
                .on_measure(move |size| reported.set(size)),
            move |ui, item| {
                let grows = item.index == 19 && taller_flag.get();
                let height = if grows { 300.dp() } else { 100.dp() };
                ui.spacer(item.size.width, height, Modifier::new().tag(item.key));
            },
        );
    }))?;
    list.jump_to_end();
    shown.settle()?;
    taller.set(true);
    shown.settle()?;
    assert_eq!(measured.get(), WINDOW.size);
    assert!(list.at_end());
    let last_row = shown.bounds_in_window(19)?;
    assert_eq!(last_row.bottom_right().y, WINDOW.size.height);
    assert_eq!(last_row.height, 300.dp());
    Ok(())
}

#[test]
fn a_list_that_measures_taller_than_its_viewport_stays_at_its_start_until_scrolled_to_its_end()
-> Result<(), TestError> {
    let list = LazyList::new();
    let mut shown = ShownView::settled(sections(&list, &Rc::default()))?;
    assert_eq!(list.scroll.offset(), Dp::ZERO);
    assert!(!list.at_end());
    list.jump_to_end();
    shown.settle()?;
    assert!(list.at_end());
    assert!(list.scroll.offset() > Dp::ZERO);
    Ok(())
}

#[test]
fn sections_are_composed_whole_before_any_is_measured_so_a_window_can_open_at_their_size()
-> Result<(), TestError> {
    let list = LazyList::new();
    let composed = Rc::default();
    let mut view = sections(&list, &composed);
    let unbounded = Proposal {
        width: None,
        height: None,
    };
    let size = measure_size_that_fits(&mut view, unbounded, &mut HalfEmMetrics)?;
    assert_eq!(*composed.borrow(), BTreeSet::from([0, 1, 2, 3]));
    let sections = Section::ALL.iter().copied().map(section_height).sum::<Dp>();
    assert_eq!(size.height, sections + GAP.get() * 3.0);
    Ok(())
}
