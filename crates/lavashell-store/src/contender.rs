// SPDX-License-Identifier: GPL-3.0-only
use crate::Store;
use lavashell_error_chain::InOrder;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::cmp::{Ordering, Reverse};
use std::error::Error;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContenderRank {
    Fallback,
    Standard,
    Preferred,
}

impl ContenderRank {
    const fn precedence(self) -> u8 {
        match self {
            Self::Fallback => 0,
            Self::Standard => 1,
            Self::Preferred => 2,
        }
    }
}

impl Ord for ContenderRank {
    fn cmp(&self, other: &Self) -> Ordering {
        self.precedence().cmp(&other.precedence())
    }
}

impl PartialOrd for ContenderRank {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeOutcome<V, E> {
    Ready(V),
    Unavailable,
    Failed(E),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeFailure<E> {
    pub name: &'static str,
    pub error: E,
}

impl<E> fmt::Display for ProbeFailure<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} fails", self.name)
    }
}

impl<E: Error + 'static> Error for ProbeFailure<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.error)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected<V, E> {
    pub name: &'static str,
    pub value: V,
    pub passed_over: Vec<ProbeFailure<E>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectionError<E> {
    NameRegisteredTwice { name: &'static str },
    NoneAvailable { failures: Vec<ProbeFailure<E>> },
}

impl<E: Error + 'static> fmt::Display for SelectionError<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NameRegisteredTwice { name } => {
                write!(formatter, "the contender {name} is registered twice")
            }
            Self::NoneAvailable { failures } if failures.is_empty() => {
                formatter.write_str("nothing registered is ready")
            }
            Self::NoneAvailable { failures } => {
                write!(
                    formatter,
                    "nothing registered is ready: {}",
                    InOrder(failures)
                )
            }
        }
    }
}

impl<E: Error + 'static> Error for SelectionError<E> {}

impl<E: NamesNextStep> NamesNextStep for SelectionError<E> {
    fn next_step(&self) -> NextStep {
        match self {
            Self::NameRegisteredTwice { .. } => NextStep::ReportTheFailure,
            Self::NoneAvailable { failures } => (failures.first())
                .map_or(NextStep::UseSupportingPlatform, |failure| {
                    failure.error.next_step()
                }),
        }
    }
}

#[derive(Clone)]
struct Contender<T> {
    name: &'static str,
    rank: ContenderRank,
    value: T,
}

#[derive(Clone)]
pub(crate) struct RankedContenders<T> {
    contenders: Vec<Contender<T>>,
}

impl<T> Default for RankedContenders<T> {
    fn default() -> Self {
        Self {
            contenders: Vec::new(),
        }
    }
}

impl<T> RankedContenders<T> {
    pub fn push(&mut self, name: &'static str, rank: ContenderRank, value: T) {
        self.contenders.push(Contender { name, rank, value });
    }

    fn first_name_registered_twice(&self) -> Option<&'static str> {
        let mut names: Vec<&'static str> = (self.contenders.iter())
            .map(|contender| contender.name)
            .collect();
        names.sort_unstable();
        names.windows(2).find_map(|pair| match pair {
            [first, second] if first == second => Some(*first),
            _ => None,
        })
    }

    fn ordered(&self) -> Vec<&Contender<T>> {
        let mut ordered: Vec<&Contender<T>> = self.contenders.iter().collect();
        ordered.sort_by_key(|contender| (Reverse(contender.rank), contender.name));
        ordered
    }

    pub fn select<V, E>(
        &self,
        mut probe: impl FnMut(&T) -> ProbeOutcome<V, E>,
    ) -> Result<Selected<V, E>, SelectionError<E>> {
        if let Some(name) = self.first_name_registered_twice() {
            return Err(SelectionError::NameRegisteredTwice { name });
        }
        let mut failures = Vec::new();
        for Contender { name, value, .. } in self.ordered() {
            match probe(value) {
                ProbeOutcome::Ready(value) => {
                    return Ok(Selected {
                        name,
                        value,
                        passed_over: failures,
                    });
                }
                ProbeOutcome::Unavailable => {}
                ProbeOutcome::Failed(error) => failures.push(ProbeFailure { name, error }),
            }
        }
        Err(SelectionError::NoneAvailable { failures })
    }
}

pub struct ContenderLayer<T> {
    contenders: RankedContenders<T>,
}

impl<T> Default for ContenderLayer<T> {
    fn default() -> Self {
        Self {
            contenders: RankedContenders::default(),
        }
    }
}

impl<T: Send + Sync + 'static> ContenderLayer<T> {
    pub fn register(store: &mut Store, name: &'static str, rank: ContenderRank, value: T) {
        store.layer(|layer: &mut Self| layer.contenders.push(name, rank, value));
    }

    pub fn select_from<V, E>(
        store: &Store,
        probe: impl FnMut(&T) -> ProbeOutcome<V, E>,
    ) -> Result<Selected<V, E>, SelectionError<E>> {
        match store.get::<Self>() {
            Some(layer) => layer.contenders.select(probe),
            None => Err(SelectionError::NoneAvailable {
                failures: Vec::new(),
            }),
        }
    }
}
