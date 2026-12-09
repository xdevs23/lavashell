// SPDX-License-Identifier: GPL-3.0-only
use super::{Closed, Offered, Receiver, Sender, State, take_waiting};
use crate::lock::wait_unpoisoned;
use crate::{Merge, Outlet};

impl<T: Merge> State<T> {
    fn awaits_items(&self) -> bool {
        self.waiting.is_empty() && !self.senders_gone()
    }
}

impl<T: Merge> Sender<T> {
    pub fn push(&self, item: T) -> Result<(), Closed> {
        if self.offer(item)? == Offered::Arrived {
            return Ok(());
        }
        let state = wait_unpoisoned(&self.shared.opened, self.shared.lock()?, |state| {
            state.receiving && state.holds(&self.id)
        })?;
        if state.receiving { Ok(()) } else { Err(Closed) }
    }
}

impl<T> Sender<T>
where
    T: Merge + Send + 'static,
    T::Key: Send,
{
    #[must_use]
    pub fn outlet<U: 'static>(
        &self,
        convert: impl Fn(U) -> T + Send + Sync + 'static,
    ) -> Outlet<U> {
        let sender = self.clone();
        Outlet::new(move |item| sender.push(convert(item)))
    }
}

impl<T: Merge> Receiver<T> {
    pub fn take(&self) -> Result<Vec<T>, Closed> {
        let mut state = self.shared.lock()?;
        state.rest_if_empty();
        let awaits_items = |state: &mut State<T>| state.awaits_items();
        let state = wait_unpoisoned(&self.shared.arrived, state, awaits_items)?;
        take_waiting(state)
    }
}
