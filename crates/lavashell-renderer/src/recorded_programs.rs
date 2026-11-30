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
    #[must_use]
    pub fn unregistered_in(registered: &lavashell_store::Store) -> Vec<Self> {
        let programs = registered.get::<ProgramLayer>();
        (Self::ALL.into_iter())
            .filter(|program| !programs.is_some_and(|programs| program.is_registered_in(programs)))
            .collect()
    }
}
