// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use std::cell::RefCell;
use std::panic::resume_unwind;
use std::rc::Rc;
use std::sync::mpsc::{self, SendError};
use std::thread;

fn recording(received: &Rc<RefCell<Vec<u32>>>) -> impl FnMut(u32) + 'static {
    let received = Rc::clone(received);
    move |message| received.borrow_mut().push(message)
}

fn send_from_another_thread(
    sender: MessageSender<u32>,
    messages: impl IntoIterator<Item = u32> + Send,
) -> Result<(), Error> {
    let sending = move || {
        messages
            .into_iter()
            .try_for_each(|message| sender.send(message))
    };
    thread::scope(|scope| scope.spawn(sending).join()).unwrap_or_else(|panic| resume_unwind(panic))
}

fn wake_counter() -> (Outlet<()>, mpsc::Receiver<()>) {
    let (woken, wakes) = mpsc::channel();
    let wake = Outlet::new(move |()| woken.send(()).map_err(|SendError(())| Closed));
    (wake, wakes)
}

#[test]
fn messages_sent_before_the_views_connect_wake_them_when_they_connect() -> Result<(), Error> {
    let (received, mut messages) = (Rc::new(RefCell::new(Vec::new())), ViewMessages::default());
    let sender = messages.add(recording(&received));
    send_from_another_thread(sender, [1, 2])?;
    let (wake, wakes) = wake_counter();
    messages.wake_on_arrival(&wake);
    assert_eq!((received.take(), wakes.try_iter().count()), (vec![], 1));
    messages.deliver();
    assert_eq!(*received.borrow(), [1, 2]);
    Ok(())
}

#[test]
fn messages_sent_while_the_views_run_wake_them_once_and_are_delivered_in_order() -> Result<(), Error>
{
    let (received, mut messages) = (Rc::new(RefCell::new(Vec::new())), ViewMessages::default());
    let sender = messages.add(recording(&received));
    let (wake, wakes) = wake_counter();
    messages.wake_on_arrival(&wake);
    assert_eq!(wakes.try_iter().count(), 1);
    send_from_another_thread(sender.clone(), [1, 2])?;
    send_from_another_thread(sender.clone(), [3])?;
    assert_eq!((received.take(), wakes.try_iter().count()), (vec![], 1));
    messages.deliver();
    assert_eq!(*received.borrow(), [1, 2, 3]);
    Ok(())
}

#[test]
fn a_message_the_handler_sends_is_delivered_on_the_next_wake() {
    let (received, mut messages) = (Rc::new(RefCell::new(Vec::new())), ViewMessages::default());
    let resent = Rc::new(RefCell::new(None::<MessageSender<u32>>));
    let mut record = recording(&received);
    let to_itself = Rc::clone(&resent);
    let sender = messages.add(move |message: u32| {
        record(message);
        if let Some(sender) = to_itself.borrow().as_ref() {
            assert_eq!(sender.send(message + 10), Ok(()));
        }
    });
    *resent.borrow_mut() = Some(sender.clone());
    let (wake, wakes) = wake_counter();
    messages.wake_on_arrival(&wake);
    assert_eq!(wakes.try_iter().count(), 1);
    assert_eq!(sender.send(1), Ok(()));
    assert_eq!(wakes.try_iter().count(), 1);
    messages.deliver();
    assert_eq!((received.take(), wakes.try_iter().count()), (vec![1], 1));
    messages.deliver();
    assert_eq!(received.take(), [11]);
}

#[test]
fn a_message_sent_after_the_views_ended_fails_to_send() {
    let mut messages = ViewMessages::default();
    let sender = messages.add(|_: u32| {});
    drop(messages);
    assert_eq!(
        send_from_another_thread(sender, [4]),
        Err(Error::SendMessage(Closed))
    );
}
