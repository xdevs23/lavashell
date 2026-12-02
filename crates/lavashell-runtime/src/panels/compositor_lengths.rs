// SPDX-License-Identifier: GPL-3.0-only
use super::RequestedExtents;
use lavashell_core::panel::PanelGeometry;
use lavashell_core::units::Dp;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Answer {
    asked: Dp,
    given: Dp,
}

impl Answer {
    fn of(asked: Option<Dp>, given: Option<Dp>) -> Option<Self> {
        Some(Self {
            asked: asked?,
            given: given?,
        })
    }

    fn length_for(self, requested: Dp) -> Option<Dp> {
        (self.asked == requested).then_some(self.given.min(requested))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Axis {
    Width,
    Height,
}

impl Axis {
    fn of(self, extents: RequestedExtents) -> Option<Dp> {
        match self {
            Self::Width => extents.width,
            Self::Height => extents.height,
        }
    }
}

pub(crate) struct CompositorLengths {
    committed: PanelGeometry,
    in_flight: VecDeque<PanelGeometry>,
    applied: RequestedExtents,
    configured: (Option<Dp>, Option<Dp>),
    answers: (Option<Answer>, Option<Answer>),
}

impl CompositorLengths {
    pub(crate) fn new(opened: PanelGeometry) -> Self {
        Self {
            committed: opened,
            in_flight: VecDeque::new(),
            applied: RequestedExtents::of(opened),
            configured: (None, None),
            answers: (None, None),
        }
    }

    pub(crate) fn committed(&mut self, geometry: PanelGeometry) {
        if geometry != self.committed {
            self.committed = geometry;
            self.in_flight.push_back(geometry);
        }
    }

    pub(crate) fn applied(&mut self, geometry: PanelGeometry) {
        if let Some(position) = self.in_flight.iter().position(|&sent| sent == geometry) {
            drop(self.in_flight.drain(..=position));
        }
        self.applied = RequestedExtents::of(geometry);
        let (width, height) = self.configured;
        self.answers = (
            Answer::of(self.applied.width, width),
            Answer::of(self.applied.height, height),
        );
    }

    pub(crate) fn configure(&mut self, width: Option<Dp>, height: Option<Dp>) {
        self.configured = (width, height);
        if self.answers_for(Axis::Width) {
            self.answers.0 = Answer::of(self.applied.width, width);
        }
        if self.answers_for(Axis::Height) {
            self.answers.1 = Answer::of(self.applied.height, height);
        }
    }

    pub(crate) fn answered(&self, requested: RequestedExtents) -> RequestedExtents {
        let length = |requested: Option<Dp>, answer: Option<Answer>| {
            requested.map(|requested| {
                (answer.and_then(|answer| answer.length_for(requested))).unwrap_or(requested)
            })
        };
        RequestedExtents {
            width: length(requested.width, self.answers.0),
            height: length(requested.height, self.answers.1),
        }
    }

    fn answers_for(&self, axis: Axis) -> bool {
        let applied = axis.of(self.applied);
        (self.in_flight.iter()).all(|&sent| axis.of(RequestedExtents::of(sent)) == applied)
    }
}

#[cfg(test)]
mod tests;
