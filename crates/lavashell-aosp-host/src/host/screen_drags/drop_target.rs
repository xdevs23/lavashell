// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use super::HOST_ACTION;
use crate::drag::DragHandling;
use crate::host::AospReports;
use crate::input::{PixelPosition, ShownSurface};
use crate::native_api::NativeApi;
use lavashell_core::FlagSet;
use lavashell_core::geometry::Point;
use lavashell_core::surface::SurfaceId;
use lavashell_core::transfer::{DragActions, DragOfferInfo, TransferId};
use lavashell_ids::{IdCounter, IdsExhausted};
use lavashell_platform::{DragDevice, DragTargetEvent};
use std::mem;

#[derive(Clone, Copy)]
pub(super) struct OfferPoint {
    surface: SurfaceId,
    point: Point,
}

impl OfferPoint {
    pub(super) fn on(shown: Option<ShownSurface>, position: PixelPosition) -> Option<Self> {
        shown.map(|shown| Self {
            surface: shown.id,
            point: shown.point(position.x, position.y),
        })
    }
}

pub(super) struct OfferReports<'reports, P: NativeApi> {
    pub(super) offer_ids: &'reports mut IdCounter,
    pub(super) device: DragDevice,
    pub(super) reports: &'reports AospReports<P>,
}

pub(super) struct DroppedOffer {
    pub(super) id: TransferId,
    pub(super) handling: DragHandling,
}

#[derive(Default)]
pub(super) struct DropTarget(Option<ActiveOffer>);

struct ActiveOffer {
    mime_types: Vec<String>,
    inside: Inside,
}

enum Inside {
    Outside,
    Unreported,
    Reported(EnteredOffer),
}

struct EnteredOffer {
    id: TransferId,
    at: OfferPoint,
    answer: DropAnswer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DropAnswer {
    Unanswered,
    Accepts,
    Refuses,
}

impl DropAnswer {
    fn handling(self) -> DragHandling {
        match self {
            Self::Accepts => DragHandling::Handled,
            Self::Unanswered | Self::Refuses => DragHandling::Unhandled,
        }
    }
}

impl DropTarget {
    pub(super) fn offer<P: NativeApi>(
        &mut self,
        mime_types: Vec<String>,
        reports: &AospReports<P>,
    ) -> DragHandling {
        self.end(reports);
        let handling = if mime_types.is_empty() {
            DragHandling::Unhandled
        } else {
            DragHandling::Handled
        };
        self.0 = Some(ActiveOffer {
            mime_types,
            inside: Inside::Outside,
        });
        handling
    }

    pub(super) fn enter(&mut self) -> DragHandling {
        let Some(offer) = &mut self.0 else {
            return DragHandling::Unhandled;
        };
        if let Inside::Outside = offer.inside {
            offer.inside = Inside::Unreported;
        }
        DragHandling::Handled
    }

    pub(super) fn move_to<P: NativeApi>(
        &mut self,
        at: Option<OfferPoint>,
        reported: OfferReports<'_, P>,
    ) -> Result<DragHandling, IdsExhausted> {
        let Some(offer) = &mut self.0 else {
            return Ok(DragHandling::Unhandled);
        };
        offer.track(at, reported)?;
        Ok(match offer.inside {
            Inside::Reported(_) => DragHandling::Handled,
            Inside::Outside | Inside::Unreported => DragHandling::Unhandled,
        })
    }

    pub(super) fn leave<P: NativeApi>(&mut self, reports: &AospReports<P>) -> DragHandling {
        let Some(offer) = &mut self.0 else {
            return DragHandling::Unhandled;
        };
        if let Inside::Reported(entered) = mem::replace(&mut offer.inside, Inside::Outside) {
            reports.report(DragTargetEvent::Leave(entered.id));
        }
        DragHandling::Handled
    }

    pub(super) fn drop_at<P: NativeApi>(
        &mut self,
        at: Option<OfferPoint>,
        reported: OfferReports<'_, P>,
    ) -> Result<Option<DroppedOffer>, IdsExhausted> {
        let Some(offer) = &mut self.0 else {
            return Ok(None);
        };
        let reports = reported.reports;
        offer.track(at, reported)?;
        let Inside::Reported(entered) = mem::replace(&mut offer.inside, Inside::Outside) else {
            return Ok(None);
        };
        reports.report(DragTargetEvent::Drop(entered.id));
        Ok(Some(DroppedOffer {
            id: entered.id,
            handling: entered.answer.handling(),
        }))
    }

    pub(super) fn answer(&mut self, id: TransferId, accepts: bool) {
        if let Some(ActiveOffer {
            inside: Inside::Reported(entered),
            ..
        }) = &mut self.0
            && entered.id == id
        {
            entered.answer = if accepts {
                DropAnswer::Accepts
            } else {
                DropAnswer::Refuses
            };
        }
    }

    pub(super) fn end<P: NativeApi>(&mut self, reports: &AospReports<P>) {
        if let Some(ActiveOffer {
            inside: Inside::Reported(entered),
            ..
        }) = self.0.take()
        {
            reports.report(DragTargetEvent::Cancelled(entered.id));
        }
    }
}

impl ActiveOffer {
    fn track<P: NativeApi>(
        &mut self,
        at: Option<OfferPoint>,
        reported: OfferReports<'_, P>,
    ) -> Result<(), IdsExhausted> {
        let OfferReports {
            offer_ids,
            device,
            reports,
        } = reported;
        match (&mut self.inside, at) {
            (Inside::Outside, _) | (Inside::Unreported, None) => {}
            (Inside::Reported(entered), Some(at)) if entered.at.surface == at.surface => {
                if entered.at.point != at.point {
                    reports.report(DragTargetEvent::Motion(entered.id, at.point));
                    entered.at = at;
                }
            }
            (Inside::Reported(_), None) => self.stop_reporting(reports),
            (Inside::Unreported | Inside::Reported(_), Some(at)) => {
                let id = TransferId(offer_ids.next_id()?);
                self.stop_reporting(reports);
                reports.report(DragTargetEvent::Enter {
                    device,
                    offer: DragOfferInfo {
                        id,
                        surface: at.surface,
                        position: at.point,
                        mime_types: self.mime_types.clone(),
                        actions: DragActions::new([HOST_ACTION]),
                        selected_action: Some(HOST_ACTION),
                    },
                });
                self.inside = Inside::Reported(EnteredOffer {
                    id,
                    at,
                    answer: DropAnswer::Unanswered,
                });
            }
        }
        Ok(())
    }

    fn stop_reporting<P: NativeApi>(&mut self, reports: &AospReports<P>) {
        if let Inside::Reported(left) = mem::replace(&mut self.inside, Inside::Unreported) {
            reports.report(DragTargetEvent::Leave(left.id));
        }
    }
}
