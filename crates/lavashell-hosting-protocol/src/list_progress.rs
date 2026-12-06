// SPDX-License-Identifier: GPL-3.0-only

use crate::UpdateBase;
use std::fmt::Debug;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListProgress<Revision> {
    NoRevision,
    Unfinished(Revision),
    Finished(Revision),
}

impl<Revision: Copy + Eq + Debug> ListProgress<Revision> {
    pub(crate) fn admit(self, base: UpdateBase<Revision>) -> Result<(), BaseNotFinished<Revision>> {
        let UpdateBase::Previous(base) = base else {
            return Ok(());
        };
        match self {
            Self::NoRevision => Err(BaseNotFinished::NoRevision { base }),
            Self::Unfinished(unfinished) => Err(BaseNotFinished::Unfinished { base, unfinished }),
            Self::Finished(finished) if finished == base => Ok(()),
            Self::Finished(finished) => {
                Err(BaseNotFinished::OtherRevisionFinished { base, finished })
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BaseNotFinished<Revision: Debug> {
    #[error("an update of revision {base:?} comes before any revision")]
    NoRevision { base: Revision },
    #[error("an update of revision {base:?} comes while revision {unfinished:?} has not finished")]
    Unfinished {
        base: Revision,
        unfinished: Revision,
    },
    #[error("an update of revision {base:?} comes after revision {finished:?} finished last")]
    OtherRevisionFinished { base: Revision, finished: Revision },
}

impl<Revision: Debug> BaseNotFinished<Revision> {
    pub fn map<Other: Debug>(self, convert: impl Fn(Revision) -> Other) -> BaseNotFinished<Other> {
        match self {
            Self::NoRevision { base } => BaseNotFinished::NoRevision {
                base: convert(base),
            },
            Self::Unfinished { base, unfinished } => BaseNotFinished::Unfinished {
                base: convert(base),
                unfinished: convert(unfinished),
            },
            Self::OtherRevisionFinished { base, finished } => {
                BaseNotFinished::OtherRevisionFinished {
                    base: convert(base),
                    finished: convert(finished),
                }
            }
        }
    }
}
