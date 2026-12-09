// SPDX-License-Identifier: GPL-3.0-only
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::task::Poll;

struct Joined<F: Future> {
    future: Pin<Box<F>>,
    output: Option<F::Output>,
}

pub(crate) async fn join_all<F: Future>(futures: impl IntoIterator<Item = F>) -> Vec<F::Output> {
    let mut joined: Vec<Joined<F>> = (futures.into_iter())
        .map(|future| Joined {
            future: Box::pin(future),
            output: None,
        })
        .collect();
    poll_fn(|context| {
        for Joined { future, output } in &mut joined {
            if output.is_none()
                && let Poll::Ready(ready) = future.as_mut().poll(context)
            {
                *output = Some(ready);
            }
        }
        if joined.iter().all(|joined| joined.output.is_some()) {
            Poll::Ready(
                (joined.iter_mut())
                    .filter_map(|joined| joined.output.take())
                    .collect(),
            )
        } else {
            Poll::Pending
        }
    })
    .await
}
