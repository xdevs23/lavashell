// SPDX-License-Identifier: GPL-3.0-only
use super::*;

const HOST_SIZE: Size = Size::new(Dp::new(400.0), Dp::new(300.0));
const GRAFT_SIZE: Size = Size::new(Dp::new(200.0), Dp::new(100.0));
const INNER_SIZE: Size = Size::new(Dp::new(160.0), Dp::new(60.0));
const WHEEL: Point = Point::new(Dp::ZERO, Dp::new(24.0));
const SPACE: InputEvent = InputEvent::Key {
    key: Key::Space,
    shift: false,
};
const F11: InputEvent = InputEvent::Key {
    key: Key::F11,
    shift: false,
};

fn at_graft(x: f64, y: f64) -> Point {
    local(20.0 + x, 20.0 + y)
}

fn text(text: &str) -> InputEvent {
    InputEvent::Text(text.to_owned())
}

struct Party {
    view: View,
    scene: Scene,
    heard: State<Vec<Heard>>,
    size: Size,
}

impl Party {
    fn new(scene: Scene, heard: State<Vec<Heard>>, view: View, size: Size) -> Self {
        Self {
            view,
            scene,
            heard,
            size,
        }
    }

    fn frame(&mut self) -> TestResult {
        advance(&mut self.scene, &mut self.view, self.size, 0)
    }

    fn heard(&self) -> Vec<Heard> {
        let heard = self.heard.get();
        self.heard.set(Vec::new());
        heard
    }

    fn graft_size(&self, namespace: NamespaceId) -> Result<Size, TestError> {
        let viewports = self.view.graft_viewports();
        let viewport = viewports
            .get(&namespace)
            .required("the viewport of the graft")?;
        assert_eq!(viewport.density, Density::ONE);
        Ok(viewport.size)
    }
}

fn host_view(
    namespace: NamespaceId,
    input: Rc<dyn GraftInput>,
    heard: &State<Vec<Heard>>,
    field: bool,
) -> View {
    let hearing = heard.clone();
    View::new(crate::platform::fixture::facts(), move |ui| {
        let root = (listening("host", &hearing))
            .size(HOST_SIZE.width, HOST_SIZE.height)
            .padding(20.dp());
        ui.layout(Axis::Vertical, root, |ui| {
            if field {
                let field = Modifier::new().size(200.dp(), 40.dp()).tag("host field");
                ui.text_input(String::new(), TextFieldOptions::default(), field, |_| {});
            }
            let graft = Modifier::new().tag("graft");
            ui.graft(namespace, GRAFT_SIZE, Rc::clone(&input), graft);
        });
    })
}

fn guest_takes(heard: &Heard) -> bool {
    match heard {
        Heard::Text(_, text) => text == "g",
        _ => false,
    }
}

fn guest_view(heard: &State<Vec<Heard>>) -> View {
    let hearing = heard.clone();
    View::new(crate::platform::fixture::facts(), move |ui| {
        let root = handling("guest", &hearing, guest_takes);
        ui.layout(Axis::Horizontal, root, |ui| {
            let (wheels, activations) = (hearing.clone(), hearing.clone());
            let wheeled = Modifier::new()
                .focusable(true)
                .on_scroll(move |delta| {
                    wheels.update(|heard| heard.push(Heard::Wheel("guest", delta)));
                })
                .on_activate(move |activation| {
                    let activated = Heard::Activated("guest", activation.position);
                    activations.update(|heard| heard.push(activated));
                });
            ui.spacer(100.dp(), 100.dp(), wheeled);
            ui.spacer(100.dp(), 100.dp(), Modifier::new());
        });
    })
}

struct Hosting {
    host: Party,
    guest: Party,
    inbox: Rc<GraftInbox>,
    namespace: NamespaceId,
}

impl Hosting {
    fn composed() -> Result<Self, TestError> {
        let mut scene = Scene::default();
        let namespace = scene.create_namespace()?;
        let (inbox, input) = inbox();
        let heard = State::new(Vec::new());
        let view = host_view(namespace, input, &heard, false);
        let mut host = Party::new(scene, heard, view, HOST_SIZE);
        host.frame()?;
        let heard = State::new(Vec::new());
        let view = guest_view(&heard);
        let mut guest = Party::new(Scene::default(), heard, view, host.graft_size(namespace)?);
        guest.frame()?;
        let mut hosting = Self {
            host,
            guest,
            inbox,
            namespace,
        };
        assert_eq!(hosting.deliver()?, []);
        Ok(hosting)
    }

    fn input(
        &mut self,
        inputs: impl IntoIterator<Item = InputEvent>,
    ) -> Result<Vec<Answer>, TestError> {
        for input in inputs {
            self.host.view.input(input);
        }
        self.deliver()
    }

    fn deliver(&mut self) -> Result<Vec<Answer>, TestError> {
        let mut answers = Vec::new();
        for delivery in self.inbox.take() {
            if let Some(ticket) = self.guest.view.receive(delivery) {
                answers.push(answer(self.host.view.bubble_unhandled(ticket)?));
            }
        }
        Ok(answers)
    }

    fn press_guest(&mut self, at: Point) -> TestResult {
        assert_eq!(
            self.input([InputEvent::Press(at), InputEvent::Release(at)])?,
            []
        );
        self.host.frame()?;
        self.guest.frame()?;
        assert_eq!(self.deliver()?, []);
        Ok(())
    }
}

#[test]
fn a_guest_view_sizes_itself_to_the_laid_out_graft() -> TestResult {
    let hosting = Hosting::composed()?;
    assert_eq!(hosting.guest.size, GRAFT_SIZE);
    assert_eq!(
        hosting.host.view.tagged_bounds(&"graft")?.size(),
        GRAFT_SIZE
    );
    Ok(())
}

#[test]
fn a_guest_view_keeps_what_it_handles_and_its_unhandled_input_reaches_the_host_handlers()
-> TestResult {
    let mut hosting = Hosting::composed()?;
    hosting.press_guest(at_graft(50.0, 50.0))?;
    assert_eq!(
        hosting.guest.heard(),
        [Heard::Activated("guest", Some(local(50.0, 50.0)))]
    );
    assert_eq!(hosting.host.view.focused_graft(), Some(hosting.namespace));
    assert_eq!(
        hosting.input([SPACE, InputEvent::KeyRelease(Key::Space)])?,
        []
    );
    assert_eq!(hosting.guest.heard(), [Heard::Activated("guest", None)]);
    assert_eq!(hosting.input([text("g")])?, []);
    assert_eq!(
        hosting.guest.heard(),
        [Heard::Text("guest", "g".to_owned())]
    );
    assert_eq!(hosting.host.heard(), []);
    let f11 = Shortcut::key(Key::F11);
    assert_eq!(hosting.input([F11])?, [Answer::Unhandled]);
    assert_eq!(hosting.guest.heard(), [Heard::Key("guest", f11)]);
    assert_eq!(hosting.host.heard(), [Heard::Key("host", f11)]);
    let x = Shortcut::key(Key::Character('x'));
    assert_eq!(hosting.input([text("x")])?, [Answer::Unhandled]);
    let typed = |node| [Heard::Text(node, "x".to_owned()), Heard::Key(node, x)];
    assert_eq!(hosting.guest.heard(), typed("guest"));
    assert_eq!(hosting.host.heard(), typed("host"));
    Ok(())
}

#[test]
fn a_wheel_over_a_guest_that_scrolls_stays_there_and_one_over_a_still_part_scrolls_the_host()
-> TestResult {
    let mut hosting = Hosting::composed()?;
    let wheel = |at| InputEvent::Scroll { at, delta: WHEEL };
    assert_eq!(hosting.input([wheel(at_graft(50.0, 50.0))])?, []);
    assert_eq!(hosting.guest.heard(), [Heard::Wheel("guest", WHEEL.y)]);
    assert_eq!(hosting.host.heard(), []);
    assert_eq!(
        hosting.input([wheel(at_graft(150.0, 50.0))])?,
        [Answer::Handled]
    );
    assert_eq!(hosting.guest.heard(), []);
    assert_eq!(hosting.host.heard(), [Heard::Wheel("host", WHEEL.y)]);
    Ok(())
}

#[test]
fn a_bubble_ticket_is_refused_by_every_view_but_the_one_that_issued_it() -> TestResult {
    let (mut first, mut second) = (Hosting::composed()?, Hosting::composed()?);
    first.press_guest(at_graft(50.0, 50.0))?;
    first.host.view.input(F11);
    first.host.view.input(F11);
    let tickets = (first.inbox.take().into_iter()).filter_map(|delivery| match delivery {
        GraftDelivery::Offered(_, ticket) => Some(ticket),
        GraftDelivery::Forwarded(_) => None,
    });
    let [refused, redeemed] = tickets.collect::<Vec<_>>().exactly("bubble tickets")?;
    assert!(second.host.view.bubble_unhandled(refused).is_err());
    assert_eq!(second.host.heard(), []);
    assert_eq!(
        answer(first.host.view.bubble_unhandled(redeemed)?),
        Answer::Unhandled
    );
    let f11 = Shortcut::key(Key::F11);
    assert_eq!(first.host.heard(), [Heard::Key("host", f11)]);
    second.press_guest(at_graft(50.0, 50.0))?;
    assert_eq!(second.input([F11])?, [Answer::Unhandled]);
    Ok(())
}

#[test]
fn the_text_session_belongs_to_the_focused_guest_and_returns_to_a_focused_host_field() -> TestResult
{
    let mut scene = Scene::default();
    let namespace = scene.create_namespace()?;
    let (inbox, input) = inbox();
    let heard = State::new(Vec::new());
    let view = host_view(namespace, input, &heard, true);
    let mut host = Party::new(scene, heard, view, HOST_SIZE);
    host.frame()?;
    let mut guest_view = View::new(crate::platform::fixture::facts(), |ui| {
        let field = Modifier::new().size(200.dp(), 40.dp()).tag("guest field");
        ui.text_input(String::new(), TextFieldOptions::default(), field, |_| {});
    });
    let mut guest_scene = Scene::default();
    let guest_size = host.graft_size(namespace)?;
    advance(&mut guest_scene, &mut guest_view, guest_size, 0)?;
    let mut deliver = |host: &mut Party, guest: &mut View| -> TestResult {
        for delivery in inbox.take() {
            assert!(guest.receive(delivery).is_none());
        }
        host.frame()?;
        advance(&mut guest_scene, guest, guest_size, 0)
    };
    press_and_release_at(&mut host.view, local(30.0, 70.0));
    deliver(&mut host, &mut guest_view)?;
    assert!(guest_view.tagged_state(&"guest field")?.focus.focused);
    assert_eq!(host.view.focused_graft(), Some(namespace));
    assert_eq!(host.view.text_session(), None);
    assert!(guest_view.text_session().is_some());
    press_and_release_at(&mut host.view, local(30.0, 30.0));
    assert_eq!(
        delivered(&inbox),
        [InputEvent::Leave, InputEvent::WindowFocus(false)]
    );
    assert!(host.view.tagged_state(&"host field")?.focus.focused);
    assert_eq!(host.view.focused_graft(), None);
    assert!(host.view.text_session().is_some());
    Ok(())
}

struct Nested {
    host: Party,
    middle: Party,
    inner: Party,
    to_middle: Rc<GraftInbox>,
    to_inner: Rc<GraftInbox>,
}

fn middle_takes(heard: &Heard) -> bool {
    matches!(heard, Heard::Text(_, text) if text == "m")
}

fn inner_takes(heard: &Heard) -> bool {
    matches!(heard, Heard::Text(_, text) if text == "i")
}

impl Nested {
    fn composed() -> Result<Self, TestError> {
        let mut scene = Scene::default();
        let to_middle_namespace = scene.create_namespace()?;
        let (to_middle, input) = inbox();
        let heard = State::new(Vec::new());
        let view = host_view(to_middle_namespace, input, &heard, false);
        let mut host = Party::new(scene, heard, view, HOST_SIZE);
        host.frame()?;
        let mut scene = Scene::default();
        let to_inner_namespace = scene.create_namespace()?;
        let (to_inner, input) = inbox();
        let heard = State::new(Vec::new());
        let hearing = heard.clone();
        let view = View::new(crate::platform::fixture::facts(), move |ui| {
            let root = handling("middle", &hearing, middle_takes).padding(10.dp());
            ui.layout(Axis::Vertical, root, |ui| {
                ui.graft(
                    to_inner_namespace,
                    INNER_SIZE,
                    Rc::clone(&input),
                    Modifier::new(),
                );
            });
        });
        let mut middle = Party::new(scene, heard, view, host.graft_size(to_middle_namespace)?);
        middle.frame()?;
        let heard = State::new(Vec::new());
        let hearing = heard.clone();
        let view = View::new(crate::platform::fixture::facts(), move |ui| {
            let root = handling("inner", &hearing, inner_takes)
                .focusable(true)
                .size(INNER_SIZE.width, INNER_SIZE.height);
            ui.layout(Axis::Vertical, root, |_| {});
        });
        let mut inner = Party::new(
            Scene::default(),
            heard,
            view,
            middle.graft_size(to_inner_namespace)?,
        );
        inner.frame()?;
        assert_eq!(inner.size, INNER_SIZE);
        let mut nested = Self {
            host,
            middle,
            inner,
            to_middle,
            to_inner,
        };
        assert_eq!(nested.input([])?, []);
        Ok(nested)
    }

    fn input(
        &mut self,
        inputs: impl IntoIterator<Item = InputEvent>,
    ) -> Result<Vec<(&'static str, Answer)>, TestError> {
        for input in inputs {
            self.host.view.input(input);
        }
        let mut answers = Vec::new();
        while !(self.to_middle.is_empty() && self.to_inner.is_empty()) {
            for delivery in self.to_middle.take() {
                let GraftDelivery::Offered(event, ticket) = delivery else {
                    assert!(self.middle.view.receive(delivery).is_none());
                    continue;
                };
                let (offered, ticket) = answered(self.middle.view.offer_input(event, ticket));
                answers.push(("middle offered", offered));
                self.bubble_to_host(ticket, &mut answers)?;
            }
            for delivery in self.to_inner.take() {
                let GraftDelivery::Offered(event, ticket) = delivery else {
                    assert!(self.inner.view.receive(delivery).is_none());
                    continue;
                };
                let (offered, ticket) = answered(self.inner.view.offer_input(event, ticket));
                answers.push(("inner offered", offered));
                if let Some(ticket) = ticket {
                    let (bubbled, ticket) = answered(self.middle.view.bubble_unhandled(ticket)?);
                    answers.push(("middle bubbled", bubbled));
                    self.bubble_to_host(ticket, &mut answers)?;
                }
            }
        }
        Ok(answers)
    }

    fn bubble_to_host(
        &mut self,
        ticket: Option<BubbleTicket>,
        answers: &mut Vec<(&'static str, Answer)>,
    ) -> TestResult {
        if let Some(ticket) = ticket {
            let (bubbled, further) = answered(self.host.view.bubble_unhandled(ticket)?);
            assert!(further.is_none());
            answers.push(("host bubbled", bubbled));
        }
        Ok(())
    }
}

#[test]
fn unhandled_input_of_an_inner_guest_bubbles_through_the_middle_view_to_the_host() -> TestResult {
    let mut nested = Nested::composed()?;
    let pressed = at_graft(15.0, 15.0);
    let pointer = [InputEvent::Press(pressed), InputEvent::Release(pressed)];
    assert_eq!(nested.input(pointer)?, []);
    assert!(nested.inner.view.text_session().is_some());
    assert_eq!(
        nested.input([text("i")])?,
        [
            ("middle offered", Answer::Forwarded),
            ("inner offered", Answer::Handled)
        ]
    );
    assert_eq!(
        nested.input([text("m")])?,
        [
            ("middle offered", Answer::Forwarded),
            ("inner offered", Answer::BubblesFurther),
            ("middle bubbled", Answer::Handled),
        ]
    );
    assert_eq!(
        nested.input([text("h")])?,
        [
            ("middle offered", Answer::Forwarded),
            ("inner offered", Answer::BubblesFurther),
            ("middle bubbled", Answer::BubblesFurther),
            ("host bubbled", Answer::Unhandled),
        ]
    );
    let typed = |node, text: &str| Heard::Text(node, text.to_owned());
    let key = |node, character| Heard::Key(node, Shortcut::key(Key::Character(character)));
    assert_eq!(
        nested.inner.heard(),
        [
            typed("inner", "i"),
            typed("inner", "m"),
            key("inner", 'm'),
            typed("inner", "h"),
            key("inner", 'h'),
        ]
    );
    assert_eq!(
        nested.middle.heard(),
        [
            typed("middle", "m"),
            typed("middle", "h"),
            key("middle", 'h')
        ]
    );
    assert_eq!(nested.host.heard(), [typed("host", "h"), key("host", 'h')]);
    let refused = {
        nested.host.view.input(text("h"));
        let deliveries = nested.to_middle.take();
        let [GraftDelivery::Offered(event, ticket)] = deliveries.exactly("one offer")? else {
            return Err(TestError::Absent("an offer to the middle view"));
        };
        assert!(
            nested
                .middle
                .view
                .offer_input(event, ticket)
                .bubbling()
                .is_none()
        );
        let [GraftDelivery::Offered(offered, ticket)] =
            nested.to_inner.take().exactly("one offer")?
        else {
            return Err(TestError::Absent("an offer to the inner view"));
        };
        assert_eq!(offered, text("h"));
        nested.host.view.bubble_unhandled(ticket)
    };
    assert!(refused.is_err());
    Ok(())
}

#[test]
fn a_guest_view_reports_whether_it_handled_input_from_another_process() -> TestResult {
    let heard = State::new(Vec::new());
    let mut guest = Party::new(
        Scene::default(),
        heard.clone(),
        guest_view(&heard),
        GRAFT_SIZE,
    );
    guest.frame()?;
    let at = local(50.0, 50.0);
    guest.view.input(InputEvent::Press(at));
    guest.view.input(InputEvent::Release(at));
    assert_eq!(guest.heard(), [Heard::Activated("guest", Some(at))]);
    assert_eq!(guest.view.answer_input(SPACE), InputAnswer::Handled);
    assert_eq!(guest.heard(), [Heard::Activated("guest", None)]);
    assert_eq!(guest.view.answer_input(F11), InputAnswer::Unhandled);
    assert_eq!(
        guest.heard(),
        [Heard::Key("guest", Shortcut::key(Key::F11))]
    );
    let wheel = |at| InputEvent::Scroll { at, delta: WHEEL };
    assert_eq!(guest.view.answer_input(wheel(at)), InputAnswer::Handled);
    assert_eq!(guest.heard(), [Heard::Wheel("guest", WHEEL.y)]);
    let beside = local(150.0, 50.0);
    assert_eq!(
        guest.view.answer_input(wheel(beside)),
        InputAnswer::Unhandled
    );
    assert_eq!(guest.heard(), []);
    Ok(())
}
