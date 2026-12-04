// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::WorkingPixel;
use std::convert::Infallible;

pub(crate) struct LastPixel<Derived> {
    last: Option<(WorkingPixel, Derived)>,
}

impl<Derived: Copy> LastPixel<Derived> {
    pub(crate) const fn new() -> Self {
        Self { last: None }
    }

    pub(crate) fn derived(
        &mut self,
        pixel: WorkingPixel,
        derive: impl FnOnce(WorkingPixel) -> Derived,
    ) -> Derived {
        let Ok(derived) = self.try_derived(pixel, |pixel| Ok::<_, Infallible>(derive(pixel)));
        derived
    }

    pub(crate) fn try_derived<Error>(
        &mut self,
        pixel: WorkingPixel,
        derive: impl FnOnce(WorkingPixel) -> Result<Derived, Error>,
    ) -> Result<Derived, Error> {
        match self.last {
            Some((last, derived)) if last == pixel => Ok(derived),
            _ => {
                let derived = derive(pixel)?;
                self.last = Some((pixel, derived));
                Ok(derived)
            }
        }
    }
}
