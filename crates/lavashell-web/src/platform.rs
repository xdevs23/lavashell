// SPDX-License-Identifier: GPL-3.0-only
use crate::animation_frames::AnimationFrames;
use crate::canvas_layout::{CanvasLayoutWatcher, content_padding, resize_canvas_backing_store};
use crate::clock::BrowserClock;
use crate::dom_input::{KeyTransition, keyboard_input, pointer_input, wheel_input};
use crate::error::WebPlatformError;
use crate::js_exception::JsException;
use crate::listeners::{DomEvent, EventListener};
use crate::mirrors::{DomMirror, DomMirrorStart, WebExtensions};
use crate::page::WebPage;
use crate::preferences::WatchedPreferences;
use crate::renderer::{RegisteredWebBackend, WebDisplay};
use crate::shortcut::shortcut_modifier;
use lavashell_actor::{EventLoop, Flow, TimedEventLoop};
use lavashell_error_chain::message_chain;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_platform::{
    Capability, Connection, EventLoopPlatform, OutputId, Platform, PlatformLinks, Reports,
    ServedOnEventLoop, SurfaceAttachment, SurfaceControl,
};
use lavashell_renderer::select_renderer;
use lavashell_store::{Selected, Store};
use lavashell_web_host::{
    AriaAction, AriaMutation, BrowserCommand, CanvasLayout, DefaultAction, DomEventHandling,
    DomTimestamp, HostOutput, MediaQueryMatches, PointerPhase, TextareaCommand, TextareaEvent,
    WebHost,
};
use send_wrapper::SendWrapper;
use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::mem;
use std::rc::Rc;
use std::sync::Arc;
use wasm_bindgen::JsCast;
use web_sys::{
    CssStyleDeclaration, Element, EventTarget, FocusEvent, HtmlCanvasElement, KeyboardEvent,
    PointerEvent, WheelEvent,
};

const MAIN_OUTPUT: OutputId = OutputId(0);

#[derive(Debug, thiserror::Error)]
pub enum WebControlError {}

impl NamesNextStep for WebControlError {
    fn next_step(&self) -> NextStep {
        match *self {}
    }
}

#[derive(Default)]
pub struct WebControl;

impl SurfaceControl for WebControl {
    type Error = WebControlError;
    type Message = ();

    fn receive(&mut self, (): ()) {}
}

pub struct WebSetup {
    pub page: WebPage,
    pub registered: Store,
    pub offered: Store,
    pub extensions: WebExtensions,
}

struct WebState {
    page: WebPage,
    host: WebHost,
    extensions: WebExtensions,
}

pub struct WebPlatform(SendWrapper<WebState>);

impl Platform for WebPlatform {
    type Setup = WebSetup;
    type Error = WebPlatformError;
    type Backend = RegisteredWebBackend;
    type Control = WebControl;

    fn connect(setup: Self::Setup) -> Result<Connection<Self>, Self::Error> {
        let WebSetup {
            page,
            registered,
            offered,
            extensions,
        } = setup;
        let clock = BrowserClock::of(page.window())?;
        let shortcut = shortcut_modifier(&page.window().navigator())?;
        let registered = Arc::new(registered);
        let display = WebDisplay::new(page.clone(), Arc::new(offered));
        let Selected { value: backend, .. } =
            select_renderer(&display, &registered).map_err(WebPlatformError::PrepareRenderer)?;
        let host = WebHost::new(MAIN_OUTPUT, shortcut);
        let host_facts = host.host_facts();
        Ok(Connection {
            platform: Self(SendWrapper::new(WebState {
                page,
                host,
                extensions,
            })),
            backend: Some(backend),
            host: host_facts,
            clock: Arc::new(clock),
            cache_directory: None,
        })
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        self.0.extensions.capabilities()
    }

    fn frame_work_hints(&self) -> Option<Arc<dyn lavashell_platform::FrameWorkHints>> {
        None
    }

    fn serve(self, links: PlatformLinks<Self::Control, Self::Backend>) -> Result<(), Self::Error> {
        drop(links);
        Err(WebPlatformError::RequiresEventLoop)
    }
}

enum MirrorCommand {
    Textarea(TextareaCommand),
    Aria(AriaMutation),
    UpdateLayout,
}

struct CanvasAttributes {
    canvas: HtmlCanvasElement,
    previous_touch_action: String,
    previous_cursor: String,
    previous_width: String,
    previous_height: String,
    added_tabindex: bool,
}

impl CanvasAttributes {
    fn configure(canvas: &HtmlCanvasElement) -> Result<Self, WebPlatformError> {
        let style = canvas.style();
        let previous_touch_action = style.get_property_value("touch-action").unwrap_or_default();
        let previous_cursor = style.get_property_value("cursor").unwrap_or_default();
        let previous_width = style.get_property_value("width").unwrap_or_default();
        let previous_height = style.get_property_value("height").unwrap_or_default();
        style
            .set_property("touch-action", "none")
            .map_err(|thrown| WebPlatformError::ConfigureCanvas(JsException::from(thrown)))?;
        let element: &Element = canvas.as_ref();
        let added_tabindex = if element.has_attribute("tabindex") {
            false
        } else {
            element
                .set_attribute("tabindex", "0")
                .map_err(|thrown| WebPlatformError::ConfigureCanvas(JsException::from(thrown)))?;
            true
        };
        Ok(Self {
            canvas: canvas.clone(),
            previous_touch_action,
            previous_cursor,
            previous_width,
            previous_height,
            added_tabindex,
        })
    }
}

fn restore_style(style: &CssStyleDeclaration, property: &str, previous: &str) {
    let restored = if previous.is_empty() {
        style.remove_property(property).map(drop)
    } else {
        style.set_property(property, previous)
    };
    if let Err(thrown) = restored {
        log::debug!(
            "cannot restore {property} on canvas: {}",
            JsException::from(thrown)
        );
    }
}

impl Drop for CanvasAttributes {
    fn drop(&mut self) {
        let style = self.canvas.style();
        restore_style(&style, "touch-action", &self.previous_touch_action);
        restore_style(&style, "cursor", &self.previous_cursor);
        restore_style(&style, "width", &self.previous_width);
        restore_style(&style, "height", &self.previous_height);
        if self.added_tabindex {
            let element: &Element = self.canvas.as_ref();
            if let Err(thrown) = element.remove_attribute("tabindex") {
                log::debug!(
                    "cannot remove added tabindex from canvas: {}",
                    JsException::from(thrown)
                );
            }
        }
    }
}

struct ActiveDom {
    event_loop: Rc<dyn TimedEventLoop>,
    canvas_attributes: CanvasAttributes,
    layout_watcher: CanvasLayoutWatcher,
    preferences: WatchedPreferences,
    listeners: Vec<EventListener>,
    animation_frames: AnimationFrames,
    mirrors: Vec<Box<dyn DomMirror>>,
    mirror_roots: Vec<web_sys::Node>,
}

impl ActiveDom {
    fn detach(self) {
        let Self {
            event_loop,
            canvas_attributes,
            layout_watcher,
            preferences,
            listeners,
            animation_frames,
            mirrors,
            mirror_roots,
        } = self;
        drop(mirrors);
        drop(mirror_roots);
        drop(listeners);
        drop(animation_frames);
        drop(preferences);
        drop(layout_watcher);
        drop(canvas_attributes);
        drop(event_loop);
    }
}

struct Serving {
    page: WebPage,
    host: WebHost,
    reports: Reports<WebControl, RegisteredWebBackend>,
    dom: Option<ActiveDom>,
    pending_mirrors: VecDeque<MirrorCommand>,
    flushing_mirrors: bool,
    served: Option<ServedOnEventLoop<WebPlatformError>>,
}

impl Serving {
    fn is_ended(&self) -> bool {
        self.served.is_none()
    }

    fn dispatch_outputs(&mut self, outputs: Vec<HostOutput>) -> Result<(), WebPlatformError> {
        for output in outputs {
            match output {
                HostOutput::View(event) => self.reports.report(event),
                HostOutput::Timing(event) => self.reports.time(event),
                HostOutput::Browser(command) => self.execute_command(command)?,
            }
        }
        Ok(())
    }

    fn execute_command(&mut self, command: BrowserCommand) -> Result<(), WebPlatformError> {
        let canvas = self.page.canvas().element();
        match command {
            BrowserCommand::ResizeCanvas(size) => {
                resize_canvas_backing_store(self.page.window(), canvas, size)?;
            }
            BrowserCommand::AttachSurface { surface, spec } => {
                let attach = spec.attach(surface, self.page.canvas().clone(), WebControl);
                self.reports
                    .attach(SurfaceAttachment::Attach(Box::new(attach)));
            }
            BrowserCommand::DetachSurface(surface) => {
                self.reports.attach(SurfaceAttachment::Detach(surface));
            }
            BrowserCommand::SetDocumentTitle(title) => {
                self.page.document().set_title(&title);
            }
            BrowserCommand::SetCursor(css) => {
                canvas
                    .style()
                    .set_property("cursor", css)
                    .map_err(|thrown| WebPlatformError::SetCursor(JsException::from(thrown)))?;
            }
            BrowserCommand::RequestAnimationFrame => {
                if let Some(dom) = &self.dom {
                    dom.animation_frames
                        .request()
                        .map_err(WebPlatformError::RequestAnimationFrame)?;
                }
            }
            BrowserCommand::CapturePointer(pointer_id) => {
                if let Err(thrown) = canvas.set_pointer_capture(pointer_id) {
                    log::debug!(
                        "{}",
                        message_chain(WebPlatformError::CapturePointer {
                            pointer_id,
                            cause: JsException::from(thrown),
                        })
                    );
                }
            }
            BrowserCommand::Textarea(command) => {
                self.pending_mirrors
                    .push_back(MirrorCommand::Textarea(command));
            }
            BrowserCommand::Aria(mutation) => {
                self.pending_mirrors
                    .push_back(MirrorCommand::Aria(mutation));
            }
        }
        Ok(())
    }

    fn owns_target(&self, target: &EventTarget) -> bool {
        let Some(node) = target.dyn_ref::<web_sys::Node>() else {
            return false;
        };
        let canvas_node: &web_sys::Node = self.page.canvas().element().as_ref();
        if canvas_node.contains(Some(node)) {
            return true;
        }
        self.dom.as_ref().is_some_and(|dom| {
            dom.mirror_roots
                .iter()
                .any(|root| root.contains(Some(node)))
        })
    }

    fn owns_focus(&self) -> bool {
        self.page
            .document()
            .active_element()
            .is_some_and(|active| self.owns_target(active.as_ref()))
    }

    fn finish_state(
        &mut self,
    ) -> (
        Option<ActiveDom>,
        Option<ServedOnEventLoop<WebPlatformError>>,
    ) {
        let served = self.served.take();
        if served.is_none() {
            return (None, None);
        }
        self.pending_mirrors.clear();
        self.flushing_mirrors = false;
        (self.dom.take(), served)
    }
}

fn finish(serving: &RefCell<Serving>, outcome: Result<(), WebPlatformError>) {
    let (dom, served) = serving.borrow_mut().finish_state();
    if let Some(dom) = dom {
        dom.detach();
    }
    if let Some(served) = served {
        served(outcome);
    }
}

fn flush_mirrors(serving: &RefCell<Serving>) {
    {
        let mut state = serving.borrow_mut();
        if state.is_ended() || state.flushing_mirrors {
            return;
        }
        state.flushing_mirrors = true;
    }
    loop {
        let next = {
            let mut state = serving.borrow_mut();
            if state.is_ended() {
                state.flushing_mirrors = false;
                return;
            }
            let Some(command) = state.pending_mirrors.pop_front() else {
                state.flushing_mirrors = false;
                return;
            };
            let Some(dom) = &mut state.dom else {
                state.flushing_mirrors = false;
                return;
            };
            if dom.mirrors.is_empty() {
                continue;
            }
            (mem::take(&mut dom.mirrors), command)
        };
        let (mut mirrors, command) = next;
        for mirror in &mut mirrors {
            match &command {
                MirrorCommand::Textarea(command) => mirror.apply_textarea(command.clone()),
                MirrorCommand::Aria(mutation) => mirror.apply_aria(mutation.clone()),
                MirrorCommand::UpdateLayout => mirror.update_layout(),
            }
        }
        let mut state = serving.borrow_mut();
        if let Some(dom) = &mut state.dom {
            dom.mirrors = mirrors;
        } else {
            state.flushing_mirrors = false;
            drop(state);
            drop(mirrors);
            return;
        }
    }
}

fn apply_host_step(
    serving: &RefCell<Serving>,
    step: impl FnOnce(&mut Serving) -> Result<(), WebPlatformError>,
) {
    let result = {
        let mut state = serving.borrow_mut();
        if state.is_ended() {
            return;
        }
        step(&mut state)
    };
    match result {
        Ok(()) => flush_mirrors(serving),
        Err(error) => finish(serving, Err(error)),
    }
}

fn apply_outputs(
    serving: &RefCell<Serving>,
    produce: impl FnOnce(&mut WebHost) -> Result<Vec<HostOutput>, WebPlatformError>,
) {
    apply_host_step(serving, |state| {
        let outputs = produce(&mut state.host)?;
        state.dispatch_outputs(outputs)
    });
}

fn apply_dom_handling(
    serving: &RefCell<Serving>,
    event: &web_sys::Event,
    produce: impl FnOnce(&mut WebHost) -> Result<DomEventHandling, WebPlatformError>,
) {
    apply_host_step(serving, |state| {
        let handling = produce(&mut state.host)?;
        if handling.default_action == DefaultAction::Prevent {
            event.prevent_default();
        }
        state.dispatch_outputs(handling.outputs)
    });
}

fn apply_textarea_event(serving: &RefCell<Serving>, event: TextareaEvent) -> DefaultAction {
    let result = {
        let mut state = serving.borrow_mut();
        if state.is_ended() {
            return DefaultAction::Run;
        }
        let handling = state.host.textarea(event);
        let default_action = handling.default_action;
        state
            .dispatch_outputs(handling.outputs)
            .map(|()| default_action)
    };
    match result {
        Ok(default_action) => {
            flush_mirrors(serving);
            default_action
        }
        Err(error) => {
            finish(serving, Err(error));
            DefaultAction::Run
        }
    }
}

fn install_dom(
    serving: &Rc<RefCell<Serving>>,
    event_loop: Rc<dyn TimedEventLoop>,
    page: &WebPage,
    extensions: WebExtensions,
) -> Result<(ActiveDom, Option<CanvasLayout>, MediaQueryMatches), WebPlatformError> {
    let window = page.window();
    let canvas = page.canvas().element();
    let canvas_attributes = CanvasAttributes::configure(canvas)?;

    let raf_serving = Rc::clone(serving);
    let animation_frames = AnimationFrames::new(window, move |timestamp: DomTimestamp| {
        apply_outputs(
            &raf_serving,
            |host| Ok(host.show_animation_frame(timestamp)),
        );
    });

    let layout_serving = Rc::clone(serving);
    let (layout_watcher, initial_layout) =
        CanvasLayoutWatcher::watch(window, canvas, move |layout| match layout {
            Ok(Some(layout)) => apply_host_step(&layout_serving, |state| {
                let outputs = state.host.change_layout(layout)?;
                state.dispatch_outputs(outputs)?;
                state.pending_mirrors.push_back(MirrorCommand::UpdateLayout);
                Ok(())
            }),
            Ok(None) => {}
            Err(error) => finish(&layout_serving, Err(error)),
        })?;

    let pref_serving = Rc::clone(serving);
    let preferences = WatchedPreferences::watch(window, move |matches| {
        apply_outputs(&pref_serving, |host| Ok(host.change_preferences(matches)));
    })?;
    let initial_preferences = preferences.matches;

    let listeners = install_input_listeners(serving, window, canvas)?;

    let owns_focus_serving = Rc::clone(serving);
    let textarea_serving = Rc::clone(serving);
    let aria_serving = Rc::clone(serving);
    let a11y_serving = Rc::clone(serving);
    let key_down_serving = Rc::clone(serving);
    let key_up_serving = Rc::clone(serving);
    let focus_serving = Rc::clone(serving);
    let blur_serving = Rc::clone(serving);
    let mirror_start = DomMirrorStart {
        page: page.clone(),
        owns_focus: Rc::new(move || owns_focus_serving.borrow().owns_focus()),
        on_textarea: Rc::new(move |event: TextareaEvent| {
            apply_textarea_event(&textarea_serving, event)
        }),
        on_aria_action: Rc::new(move |action: AriaAction| {
            apply_outputs(&aria_serving, |host| Ok(host.act_on_aria(action)));
        }),
        on_accessibility_active: Rc::new(move |active: bool| {
            apply_outputs(&a11y_serving, |host| Ok(host.change_accessibility(active)));
        }),
        on_key_down: Rc::new(move |event: &KeyboardEvent| {
            handle_key_event(&key_down_serving, event, KeyTransition::Down);
        }),
        on_key_up: Rc::new(move |event: &KeyboardEvent| {
            handle_key_event(&key_up_serving, event, KeyTransition::Up);
        }),
        on_focus: Rc::new(move || {
            apply_outputs(&focus_serving, |host| Ok(host.change_focus(true)));
        }),
        on_blur: Rc::new(move |event: &FocusEvent| {
            handle_blur_event(&blur_serving, event);
        }),
    };
    let started_mirrors = extensions.start(&mirror_start)?;

    Ok((
        ActiveDom {
            event_loop,
            canvas_attributes,
            layout_watcher,
            preferences,
            listeners,
            animation_frames,
            mirrors: started_mirrors.mirrors,
            mirror_roots: started_mirrors.roots,
        },
        initial_layout,
        initial_preferences,
    ))
}

fn handle_key_event(serving: &RefCell<Serving>, event: &KeyboardEvent, transition: KeyTransition) {
    let input = keyboard_input(event, transition);
    apply_dom_handling(serving, event.as_ref(), |host| {
        host.key(&input).map_err(WebPlatformError::from)
    });
}

fn handle_blur_event(serving: &RefCell<Serving>, event: &FocusEvent) {
    if let Some(next) = event.related_target()
        && serving.borrow().owns_target(&next)
    {
        return;
    }
    apply_outputs(serving, |host| Ok(host.change_focus(false)));
}

fn install_input_listeners(
    serving: &Rc<RefCell<Serving>>,
    window: &web_sys::Window,
    canvas: &HtmlCanvasElement,
) -> Result<Vec<EventListener>, WebPlatformError> {
    let mut listeners = Vec::new();
    for (dom_event, phase) in [
        (DomEvent::PointerDown, PointerPhase::Down),
        (DomEvent::PointerMove, PointerPhase::Move),
        (DomEvent::PointerUp, PointerPhase::Up),
        (DomEvent::PointerCancel, PointerPhase::Cancel),
        (DomEvent::PointerLeave, PointerPhase::Leave),
    ] {
        let target_serving = Rc::clone(serving);
        let pointer_window = window.clone();
        let pointer_canvas = canvas.clone();
        listeners.push(EventListener::listen(
            canvas,
            dom_event,
            move |event: PointerEvent| {
                let padding = content_padding(&pointer_window, &pointer_canvas);
                match pointer_input(&event, phase, padding) {
                    Ok((input, earlier)) => apply_outputs(&target_serving, |host| {
                        host.pointer_motion(&input, &earlier)
                            .map_err(WebPlatformError::from)
                    }),
                    Err(error) => {
                        log::debug!("ignored unknown pointer event: {}", message_chain(error));
                    }
                }
            },
        )?);
    }

    let wheel_serving = Rc::clone(serving);
    let wheel_window = window.clone();
    let wheel_canvas = canvas.clone();
    listeners.push(EventListener::listen(
        canvas,
        DomEvent::Wheel,
        move |event: WheelEvent| {
            let padding = content_padding(&wheel_window, &wheel_canvas);
            match wheel_input(&event, padding) {
                Ok(input) => {
                    apply_dom_handling(&wheel_serving, event.as_ref(), |host| {
                        Ok(host.wheel(&input))
                    });
                }
                Err(error) => log::debug!("ignored unknown wheel event: {}", message_chain(error)),
            }
        },
    )?);

    for (dom_event, transition) in [
        (DomEvent::KeyDown, KeyTransition::Down),
        (DomEvent::KeyUp, KeyTransition::Up),
    ] {
        let key_serving = Rc::clone(serving);
        listeners.push(EventListener::listen(
            canvas,
            dom_event,
            move |event: KeyboardEvent| handle_key_event(&key_serving, &event, transition),
        )?);
    }

    let focus_serving = Rc::clone(serving);
    listeners.push(EventListener::listen(
        canvas,
        DomEvent::Focus,
        move |_: FocusEvent| {
            apply_outputs(&focus_serving, |host| Ok(host.change_focus(true)));
        },
    )?);

    let blur_serving = Rc::clone(serving);
    listeners.push(EventListener::listen(
        canvas,
        DomEvent::Blur,
        move |event: FocusEvent| handle_blur_event(&blur_serving, &event),
    )?);

    Ok(listeners)
}

fn canvas_is_focused(page: &WebPage) -> bool {
    let Some(active) = page.document().active_element() else {
        return false;
    };
    let canvas_element: &Element = page.canvas().element().as_ref();
    active.unchecked_ref::<web_sys::Node>() == canvas_element.unchecked_ref::<web_sys::Node>()
}

impl EventLoopPlatform for WebPlatform {
    fn serve_on(
        self,
        event_loop: Rc<dyn TimedEventLoop>,
        links: PlatformLinks<Self::Control, Self::Backend>,
        served: ServedOnEventLoop<Self::Error>,
    ) {
        let WebState {
            page,
            host,
            extensions,
        } = self.0.take();
        let PlatformLinks { reports, requests } = links;
        let serving = Rc::new(RefCell::new(Serving {
            page: page.clone(),
            host,
            reports,
            dom: None,
            pending_mirrors: VecDeque::new(),
            flushing_mirrors: false,
            served: Some(served),
        }));

        let installed = install_dom(&serving, Rc::clone(&event_loop), &page, extensions);
        let (dom, initial_layout, initial_preferences) = match installed {
            Ok(installed) => installed,
            Err(error) => {
                finish(&serving, Err(error));
                return;
            }
        };
        if serving.borrow().is_ended() {
            dom.detach();
            return;
        }
        serving.borrow_mut().dom = Some(dom);

        let initial_focus = canvas_is_focused(&page);
        apply_outputs(&serving, |host| {
            let mut outputs = match initial_layout {
                Some(layout) => host.change_layout(layout)?,
                None => Vec::new(),
            };
            outputs.extend(host.change_preferences(initial_preferences));
            outputs.extend(host.change_focus(initial_focus));
            Ok(outputs)
        });
        if serving.borrow().is_ended() {
            return;
        }

        let requests = Rc::new(requests);
        let turn_requests = Rc::clone(&requests);
        let turn_serving = Rc::clone(&serving);
        let actors_loop: &dyn EventLoop = event_loop.as_ref();
        let wake = actors_loop.add_turns(Box::new(move || {
            if turn_serving.borrow().is_ended() {
                return Flow::Stop;
            }
            if let Ok(arrived) = turn_requests.take_arrived() {
                for request in arrived {
                    apply_outputs(&turn_serving, |host| {
                        host.request(request).map_err(WebPlatformError::from)
                    });
                    if turn_serving.borrow().is_ended() {
                        return Flow::Stop;
                    }
                }
                Flow::Continue
            } else {
                finish(&turn_serving, Ok(()));
                Flow::Stop
            }
        }));
        requests.on_arrival(move || wake());
    }
}
