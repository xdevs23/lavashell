// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::geometry::{Size, Viewport};
use lavashell_core::input_method::{TextCommand, TextSession};
use lavashell_core::platform::PlatformFacts;
use lavashell_core::reactive::State;
use lavashell_core::scene::tree::{NamespaceId, NamespaceIds};
use lavashell_core::surface::SurfaceId;
use lavashell_core::ui::{Modifier, Ui};
use lavashell_core::view::{
    BubbleTicket, Cursor, ForeignBubbleTicket, GraftInbox, GraftInput, InputOutcome, ShownCursor,
    View, ViewKey,
};
use lavashell_ids::IdsExhausted;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::{Rc, Weak};
use std::time::Duration;

#[derive(Clone)]
pub struct HostedViews(Rc<RefCell<Registry>>);

#[derive(Clone)]
pub struct HostedView(Rc<Hosted>);

#[derive(Default)]
struct Registry {
    ids: NamespaceIds,
    platform: PlatformFacts,
    live: BTreeMap<NamespaceId, Weak<Hosted>>,
    fresh: Vec<Weak<Hosted>>,
}

pub(crate) struct Hosted {
    namespace: NamespaceId,
    inbox: Rc<GraftInbox>,
    view: RefCell<View>,
    owner: RefCell<Option<ViewKey>>,
    host: Cell<Option<Host>>,
    ownership: State<()>,
    registry: Weak<RefCell<Registry>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Host {
    Surface(SurfaceId),
    Hosted(NamespaceId),
}

pub(crate) enum TicketEnd {
    Settled,
    HostGone,
    Foreign,
}

pub(crate) struct SourcedSession {
    pub source: ViewKey,
    pub session: TextSession,
}

impl HostedViews {
    pub(crate) fn new() -> Self {
        Self(Rc::default())
    }

    pub fn create(
        &self,
        compose: impl FnMut(&mut Ui) + 'static,
    ) -> Result<HostedView, IdsExhausted> {
        let mut registry = self.0.borrow_mut();
        let namespace = registry.ids.next_id()?;
        let hosted = Rc::new(Hosted {
            namespace,
            inbox: Rc::default(),
            view: RefCell::new(View::new(registry.platform.clone(), compose)),
            owner: RefCell::new(None),
            host: Cell::new(None),
            ownership: State::new(()),
            registry: Rc::downgrade(&self.0),
        });
        registry.live.extend([(namespace, Rc::downgrade(&hosted))]);
        registry.fresh.push(Rc::downgrade(&hosted));
        Ok(HostedView(hosted))
    }

    pub(crate) fn provide_platform(&self, platform: &PlatformFacts) {
        self.0.borrow_mut().platform = platform.clone();
        for hosted in self.live() {
            hosted.view.borrow().provide_platform(platform.clone());
        }
    }

    pub(crate) fn live(&self) -> Vec<Rc<Hosted>> {
        (self.0.borrow().live.values())
            .filter_map(Weak::upgrade)
            .collect()
    }

    pub(crate) fn take_fresh(&self) -> Vec<Rc<Hosted>> {
        let fresh = std::mem::take(&mut self.0.borrow_mut().fresh);
        fresh.iter().filter_map(Weak::upgrade).collect()
    }

    fn get(&self, namespace: NamespaceId) -> Option<Rc<Hosted>> {
        self.0.borrow().live.get(&namespace)?.upgrade()
    }

    pub(crate) fn guest_of(&self, host: &View, namespace: NamespaceId) -> Option<Rc<Hosted>> {
        self.get(namespace)
            .filter(|guest| guest.owner.borrow().as_ref() == Some(host.key()))
    }

    pub(crate) fn guests_in(&self, host: &View) -> Vec<(Rc<Hosted>, Viewport)> {
        (host.graft_viewports().into_iter())
            .filter_map(|(namespace, viewport)| Some((self.guest_of(host, namespace)?, viewport)))
            .collect()
    }

    pub(crate) fn grafted_within(&self, view: &View) -> BTreeSet<NamespaceId> {
        let mut grafted: BTreeSet<NamespaceId> = view.grafts().collect();
        let mut hosts: Vec<Rc<Hosted>> = (grafted.iter())
            .filter_map(|namespace| self.guest_of(view, *namespace))
            .collect();
        while let Some(host) = hosts.pop() {
            let host_view = host.view.borrow();
            for namespace in host_view.grafts() {
                if grafted.contains(&namespace) {
                    continue;
                }
                grafted.extend([namespace]);
                hosts.extend(self.guest_of(&host_view, namespace));
            }
        }
        grafted
    }

    pub(crate) fn release_ungrafted(&self, grafting: &HashMap<ViewKey, BTreeSet<NamespaceId>>) {
        for guest in self.live() {
            let ungrafted = guest.owner.borrow().as_ref().is_some_and(|owner| {
                !(grafting.get(owner)).is_some_and(|grafts| grafts.contains(&guest.namespace))
            });
            if ungrafted {
                guest.release();
            }
        }
    }

    pub(crate) fn needs_frame_in(&self, surface: SurfaceId) -> bool {
        (self.live().iter()).any(|hosted| {
            self.surface_of(hosted) == Some(surface) && hosted.view.borrow().needs_visual_frame()
        })
    }

    pub(crate) fn next_deadline_in(&self, surface: SurfaceId) -> Option<Duration> {
        (self.live().iter())
            .filter(|hosted| self.surface_of(hosted) == Some(surface))
            .filter_map(|hosted| hosted.view.borrow().next_deadline())
            .min()
    }

    fn surface_of(&self, hosted: &Hosted) -> Option<SurfaceId> {
        let mut host = hosted.host.get()?;
        let mut hosts_left = self.0.borrow().live.len();
        loop {
            match host {
                Host::Surface(surface) => return Some(surface),
                Host::Hosted(namespace) => {
                    hosts_left = hosts_left.checked_sub(1)?;
                    host = self.get(namespace)?.host.get()?;
                }
            }
        }
    }

    fn focused_guest(&self, view: &View) -> Option<Rc<Hosted>> {
        let mut focused = self.guest_of(view, view.focused_graft()?)?;
        loop {
            let inner = {
                let focused_view = focused.view.borrow();
                (focused_view.focused_graft())
                    .and_then(|namespace| self.guest_of(&focused_view, namespace))
            };
            match inner {
                Some(inner) => focused = inner,
                None => return Some(focused),
            }
        }
    }

    pub(crate) fn text_session(&self, view: &View) -> Option<SourcedSession> {
        let sourced = |view: &View| {
            Some(SourcedSession {
                source: view.key().clone(),
                session: view.text_session()?,
            })
        };
        match self.focused_guest(view) {
            Some(guest) => sourced(&guest.view.borrow()),
            None => sourced(view),
        }
    }

    pub(crate) fn apply_text(&self, view: &mut View, command: TextCommand) {
        match self.focused_guest(view) {
            Some(guest) => guest.view.borrow_mut().apply_text(command),
            None => view.apply_text(command),
        }
    }

    pub(crate) fn cursor(&self, view: &View) -> Cursor {
        match view.cursor() {
            ShownCursor::Own(cursor) => cursor,
            ShownCursor::Grafted(namespace) => (self.guest_of(view, namespace))
                .map_or_else(Cursor::default, |guest| self.cursor(&guest.view.borrow())),
        }
    }

    pub(crate) fn deliver(&self, mut redeem: impl FnMut(SurfaceId, BubbleTicket) -> TicketEnd) {
        loop {
            let pending: Vec<Rc<Hosted>> = (self.live().into_iter())
                .filter(|hosted| !hosted.inbox.is_empty())
                .collect();
            if pending.is_empty() {
                return;
            }
            for hosted in pending {
                for delivery in hosted.inbox.take() {
                    let ticket = hosted.view.borrow_mut().receive(delivery);
                    if let Some(ticket) = ticket {
                        self.bubble(&hosted, ticket, &mut redeem);
                    }
                }
            }
        }
    }

    fn bubble(
        &self,
        hosted: &Hosted,
        ticket: BubbleTicket,
        redeem: &mut impl FnMut(SurfaceId, BubbleTicket) -> TicketEnd,
    ) {
        let end = match hosted.host.get() {
            Some(Host::Surface(surface)) => redeem(surface, ticket),
            Some(Host::Hosted(namespace)) => match self.get(namespace) {
                Some(host) => {
                    let redeemed = host.view.borrow_mut().bubble_unhandled(ticket);
                    match redeemed.map(InputOutcome::bubbling) {
                        Ok(Some(further)) => return self.bubble(&host, further, redeem),
                        Ok(None) => TicketEnd::Settled,
                        Err(ForeignBubbleTicket) => TicketEnd::Foreign,
                    }
                }
                None => TicketEnd::HostGone,
            },
            None => TicketEnd::HostGone,
        };
        match end {
            TicketEnd::Settled => {}
            TicketEnd::HostGone => log::debug!(
                "input that hosted view {} left unhandled ends with it since it has no host now",
                hosted.namespace
            ),
            TicketEnd::Foreign => log::warn!(
                "input that hosted view {} left unhandled carries a ticket its host did not issue",
                hosted.namespace
            ),
        }
    }
}

impl HostedView {
    pub fn graft(&self, ui: &mut Ui, size: Size, modifier: Modifier) {
        let hosted = &self.0;
        hosted.ownership.track();
        if hosted.claim(ui.view_key()) {
            let input: Rc<dyn GraftInput> = hosted.inbox.clone();
            ui.graft(hosted.namespace, size, input, modifier);
        } else {
            ui.spacer(size.width, size.height, modifier);
        }
    }
}

impl Hosted {
    pub(crate) fn namespace(&self) -> NamespaceId {
        self.namespace
    }

    pub(crate) fn view(&self) -> &RefCell<View> {
        &self.view
    }

    pub(crate) fn set_host(&self, host: Host) {
        self.host.set(Some(host));
    }

    fn claim(&self, key: &ViewKey) -> bool {
        let mut owner = self.owner.borrow_mut();
        owner.get_or_insert_with(|| key.clone()) == key
    }

    fn release(&self) {
        *self.owner.borrow_mut() = None;
        self.host.set(None);
        self.ownership.set(());
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        self.inbox.close();
        self.ownership.set(());
        if let Some(registry) = self.registry.upgrade() {
            let namespace = self.namespace;
            (registry.borrow_mut().live).retain(|live, _| *live != namespace);
        }
    }
}
