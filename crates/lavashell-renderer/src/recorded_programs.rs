// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::ProgramLayer;
use lavashell_draw_glass::{OutlineLens, RoundedLens, UnionLens};
use lavashell_enum_values::enum_with_values;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RecordedProgram {
        RoundedLens,
        UnionLens,
        OutlineLens,
    }

    pub const ALL;
}

impl RecordedProgram {
    #[must_use]
    pub fn is_registered_in(self, programs: &ProgramLayer) -> bool {
        match self {
            Self::RoundedLens => programs.contains::<RoundedLens>(),
            Self::UnionLens => programs.contains::<UnionLens>(),
            Self::OutlineLens => programs.contains::<OutlineLens>(),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn unregistered_in(
        registered: &lavashell_store::Store,
    ) -> Result<Vec<Self>, lavashell_draw::ProgramRegisteredTwice> {
        let programs = ProgramLayer::registered_in(registered)?;
        Ok((Self::ALL.into_iter())
            .filter(|program| !program.is_registered_in(&programs))
            .collect())
    }
}
