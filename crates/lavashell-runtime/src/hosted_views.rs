// SPDX-License-Identifier: GPL-3.0-only
mod accessibility;
mod process_guest;

pub use process_guest::ProcessGuest;

use lavashell_actor::Outlet;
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
use lavashell_platform::{ExportedSurfaceQueue, ExportedSurfaces};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::{Rc, Weak};
use std::time::Duration;

#[derive(Clone)]
pub struct HostedViews {
    registry: Rc<RefCell<Registry>>,
    exported_surfaces: ExportedSurfaces,
}

#[derive(Clone)]
pub struct HostedView(Rc<Hosted>);

#[derive(Default)]
struct Registry {
    ids: NamespaceIds,
    platform: PlatformFacts,
    live: BTreeMap<NamespaceId, Weak<Hosted>>,
    fresh: Vec<Weak<Hosted>>,
    wake: Option<Outlet<()>>,
}

pub(crate) struct Hosted {
    namespace: NamespaceId,
    inbox: Rc<GraftInbox>,
    guest: Guest,
    owner: RefCell<Option<ViewKey>>,
    host: Cell<Option<Host>>,
    ownership: State<()>,
    registry: Weak<RefCell<Registry>>,
}

pub(crate) enum Guest {
    View(Box<RefCell<View>>),
    Process(Box<dyn ProcessGuest>),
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SessionSource {
    View(ViewKey),
    Process(NamespaceId),
}

pub(crate) struct SourcedSession {
    pub source: SessionSource,
    pub session: TextSession,
}

impl SourcedSession {
    fn of_view(view: &View) -> Option<Self> {
        Some(Self {
            source: SessionSource::View(view.key().clone()),
            session: view.text_session()?,
        })
    }
}

impl HostedViews {
    pub(crate) fn new() -> (Self, ExportedSurfaceQueue) {
        let (exported_surfaces, queue) = ExportedSurfaces::channel();
        (
            Self {
                registry: Rc::new(RefCell::new(Registry::default())),
                exported_surfaces,
            },
            queue,
        )
    }

    #[must_use]
    pub fn exported_surfaces(&self) -> ExportedSurfaces {
        self.exported_surfaces.clone()
    }

    pub fn create(
        &self,
        compose: impl FnMut(&mut Ui) + 'static,
    ) -> Result<HostedView, IdsExhausted> {
        let platform = self.registry.borrow().platform.clone();
        let mut view = View::new(platform, compose);
        view.set_accessibility_active(false);
        let hosted = self.register(Guest::View(Box::new(RefCell::new(view))))?;
        self.registry
            .borrow_mut()
            .fresh
            .push(Rc::downgrade(&hosted));
        Ok(HostedView(hosted))
    }

    pub fn create_for_process(
        &self,
        guest: impl ProcessGuest + 'static,
    ) -> Result<HostedView, IdsExhausted> {
        let wake = self.registry.borrow().wake.clone();
        if let Some(wake) = wake {
            guest.wake_on_arrival(wake);
        }
        Ok(HostedView(self.register(Guest::Process(Box::new(guest)))?))
    }

    fn register(&self, guest: Guest) -> Result<Rc<Hosted>, IdsExhausted> {
        let mut registry = self.registry.borrow_mut();
        let namespace = registry.ids.next_id()?;
        let hosted = Rc::new(Hosted {
            namespace,
            inbox: Rc::default(),
            guest,
            owner: RefCell::new(None),
            host: Cell::new(None),
            ownership: State::new(()),
            registry: Rc::downgrade(&self.registry),
        });
        registry.live.extend([(namespace, Rc::downgrade(&hosted))]);
        Ok(hosted)
    }

    pub(crate) fn wake_on_arrival(&self, wake: &Outlet<()>) {
        self.registry.borrow_mut().wake = Some(wake.clone());
        for hosted in self.live() {
            if let Guest::Process(guest) = &hosted.guest {
                guest.wake_on_arrival(wake.clone());
            }
        }
    }

    pub(crate) fn provide_platform(&self, platform: &PlatformFacts) {
        self.registry.borrow_mut().platform = platform.clone();
        for hosted in self.live() {
            if let Some(view) = hosted.view() {
                view.borrow().provide_platform(platform.clone());
            }
        }
    }

    pub(crate) fn live(&self) -> Vec<Rc<Hosted>> {
        (self.registry.borrow().live.values())
            .filter_map(Weak::upgrade)
            .collect()
    }

    pub(crate) fn take_fresh(&self) -> Vec<Rc<Hosted>> {
        let fresh = std::mem::take(&mut self.registry.borrow_mut().fresh);
        fresh.iter().filter_map(Weak::upgrade).collect()
    }

    fn get(&self, namespace: NamespaceId) -> Option<Rc<Hosted>> {
        self.registry.borrow().live.get(&namespace)?.upgrade()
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
            let Some(host_view) = host.view() else {
                continue;
            };
            let host_view = host_view.borrow();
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
                self.deactivate_accessibility_tree(&guest);
                guest.release();
            }
        }
    }

    pub(crate) fn needs_frame_in(&self, surface: SurfaceId, now: Duration) -> bool {
        (self.live().iter()).any(|hosted| {
            self.surface_of(hosted) == Some(surface)
                && match &hosted.guest {
                    Guest::View(view) => view.borrow().needs_visual_frame(),
                    Guest::Process(guest) => guest.needs_frame(now),
                }
        })
    }

    pub(crate) fn next_deadline_in(&self, surface: SurfaceId) -> Option<Duration> {
        (self.live().iter())
            .filter(|hosted| self.surface_of(hosted) == Some(surface))
            .filter_map(|hosted| match &hosted.guest {
                Guest::View(view) => view.borrow().next_deadline(),
                Guest::Process(guest) => guest.next_deadline(),
            })
            .min()
    }

    pub(crate) fn presented_in(&self, surface: SurfaceId, at: Duration, refresh: Option<Duration>) {
        for hosted in self.live() {
            if self.surface_of(&hosted) == Some(surface)
                && let Guest::Process(guest) = &hosted.guest
            {
                guest.presented(at, refresh);
            }
        }
    }

    fn surface_of(&self, hosted: &Hosted) -> Option<SurfaceId> {
        let mut host = hosted.host.get()?;
        let mut hosts_left = self.registry.borrow().live.len();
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
            let inner = focused.view().and_then(|focused_view| {
                let focused_view = focused_view.borrow();
                (focused_view.focused_graft())
                    .and_then(|namespace| self.guest_of(&focused_view, namespace))
            });
            match inner {
                Some(inner) => focused = inner,
                None => return Some(focused),
            }
        }
    }

    pub(crate) fn text_session(&self, view: &View) -> Option<SourcedSession> {
        let Some(guest) = self.focused_guest(view) else {
            return SourcedSession::of_view(view);
        };
        match &guest.guest {
            Guest::View(view) => SourcedSession::of_view(&view.borrow()),
            Guest::Process(process) => Some(SourcedSession {
                source: SessionSource::Process(guest.namespace),
                session: process.text_session()?,
            }),
        }
    }

    pub(crate) fn apply_text(&self, view: &mut View, command: TextCommand) {
        let Some(guest) = self.focused_guest(view) else {
            view.apply_text(command);
            return;
        };
        match &guest.guest {
            Guest::View(view) => view.borrow_mut().apply_text(command),
            Guest::Process(process) => process.apply_text(command),
        }
    }

    pub(crate) fn cursor(&self, view: &View) -> Cursor {
        match view.cursor() {
            ShownCursor::Own(cursor) => cursor,
            ShownCursor::Grafted(namespace) => {
                (self.guest_of(view, namespace)).map_or_else(Cursor::default, |guest| match &guest
                    .guest
                {
                    Guest::View(view) => self.cursor(&view.borrow()),
                    Guest::Process(process) => process.cursor(),
                })
            }
        }
    }

    pub(crate) fn deliver(&self, mut redeem: impl FnMut(SurfaceId, BubbleTicket) -> TicketEnd) {
        loop {
            for hosted in self.live() {
                if let Guest::Process(guest) = &hosted.guest {
                    for ticket in guest.receive() {
                        self.bubble(&hosted, ticket, &mut redeem);
                    }
                }
            }
            let pending: Vec<Rc<Hosted>> = (self.live().into_iter())
                .filter(|hosted| !hosted.inbox.is_empty())
                .collect();
            if pending.is_empty() {
                return;
            }
            for hosted in pending {
                for delivery in hosted.inbox.take() {
                    match &hosted.guest {
                        Guest::View(view) => {
                            let ticket = view.borrow_mut().receive(delivery);
                            if let Some(ticket) = ticket {
                                self.bubble(&hosted, ticket, &mut redeem);
                            }
                        }
                        Guest::Process(guest) => guest.deliver(delivery),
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
                Some(host) => match host.view() {
                    Some(host_view) => {
                        let redeemed = host_view.borrow_mut().bubble_unhandled(ticket);
                        match redeemed.map(InputOutcome::bubbling) {
                            Ok(Some(further)) => return self.bubble(&host, further, redeem),
                            Ok(None) => TicketEnd::Settled,
                            Err(ForeignBubbleTicket) => TicketEnd::Foreign,
                        }
                    }
                    None => TicketEnd::HostGone,
                },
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

    pub(crate) fn view(&self) -> Option<&RefCell<View>> {
        match &self.guest {
            Guest::View(view) => Some(view),
            Guest::Process(_) => None,
        }
    }

    pub(crate) fn guest(&self) -> &Guest {
        &self.guest
    }

    pub(crate) fn set_host(&self, host: Host) {
        self.host.set(Some(host));
    }

    fn claim(&self, key: &ViewKey) -> bool {
        let mut owner = self.owner.borrow_mut();
        owner.get_or_insert_with(|| key.clone()) == key
    }

    pub(crate) fn set_accessibility_active(&self, active: bool) {
        match &self.guest {
            Guest::View(view) => {
                let mut view = view.borrow_mut();
                view.set_accessibility_active(active);
                view.set_accessibility_text_geometry(active);
            }
            Guest::Process(process) => process.set_accessibility_active(active),
        }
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
