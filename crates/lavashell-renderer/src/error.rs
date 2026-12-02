// SPDX-License-Identifier: GPL-3.0-only
use crate::fonts::RegisteredFont;
use lavashell_core::prelude::{ShaderFillId, SourceFilterId};
use lavashell_effect_quality::EffectId;
use lavashell_error_chain::InOrder;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_ids::IdsExhausted;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the {font} does not contain a font face")]
    ReadFontFace {
        font: RegisteredFont,
        #[source]
        source: Box<lavashell_draw_fonts::FontError>,
    },
    #[error("the effect {0:?} is registered twice")]
    DuplicateEffect(EffectId),
    #[error("the effect {0:?} that the renderer draws its scenes with is not registered")]
    UnregisteredEffect(EffectId),
    #[error("the source filter {0:?} is registered twice")]
    DuplicateSourceFilter(SourceFilterId),
    #[error("the shader fill {0:?} is registered twice")]
    DuplicateShaderFill(ShaderFillId),
    #[error("cannot read the programs registered for drawing")]
    ReadPrograms(#[source] lavashell_draw::ProgramRegisteredTwice),
    #[error("the transform from dp to the output pixels of the surface cannot be drawn")]
    OutputTransform(#[source] lavashell_draw::DrawError),
    #[error("the clear color of the surface cannot be drawn")]
    ClearColor(#[source] lavashell_draw::DrawError),
    #[error("the damage of the frame cannot be converted to output pixels")]
    Damage(#[source] lavashell_draw::DrawError),
    #[error("the scene image cannot be placed on the surface")]
    SceneImage(#[source] lavashell_draw::DrawError),
    #[error("cannot plan the frame of the surface")]
    Plan(#[source] lavashell_draw::DrawError),
    #[error("every id of a timed pass is used")]
    NumberTimingLabel(#[source] IdsExhausted),
    #[error("{}", InOrder(.0))]
    Several(Vec<Error>),
}

impl NamesNextStep for Error {
    fn next_step(&self) -> NextStep {
        match self {
            Self::ReadFontFace { .. } => NextStep::ReplaceTheFontFile,
            Self::DuplicateEffect(_)
            | Self::UnregisteredEffect(_)
            | Self::DuplicateSourceFilter(_)
            | Self::DuplicateShaderFill(_)
            | Self::NumberTimingLabel(_) => NextStep::ReportTheFailure,
            Self::OutputTransform(failure)
            | Self::ClearColor(failure)
            | Self::Damage(failure)
            | Self::SceneImage(failure)
            | Self::Plan(failure) => failure.next_step(),
            Self::ReadPrograms(failure) => failure.next_step(),
            Self::Several(failures) => failures.next_step(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FontRegistrationError {
    #[error("cannot read the font file {}", path.display())]
    ReadFont {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("a font is registered twice under the alias {0}")]
    DuplicateFontAlias(String),
    #[error("the font alias {alias} is registered with an empty list of font files")]
    NoFontFiles { alias: String },
}

impl NamesNextStep for FontRegistrationError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::ReadFont { .. } => NextStep::ReplaceTheFontFile,
            Self::DuplicateFontAlias(_) | Self::NoFontFiles { .. } => NextStep::ReportTheFailure,
        }
    }
}

pub trait MultipleFailures: Sized {
    fn several(failures: Vec<Self>) -> Self;

    fn into_failures(self) -> Vec<Self>;
}

impl MultipleFailures for Error {
    fn several(failures: Vec<Self>) -> Self {
        Self::Several(failures)
    }

    fn into_failures(self) -> Vec<Self> {
        match self {
            Self::Several(failures) => failures,
            failure => vec![failure],
        }
    }
}

pub struct FailureList<E>(Vec<E>);

impl<E> Default for FailureList<E> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<E: MultipleFailures> FailureList<E> {
    pub fn add(&mut self, result: Result<(), E>) {
        if let Err(error) = result {
            self.push(error);
        }
    }

    pub fn push(&mut self, error: E) {
        self.0.extend(error.into_failures());
    }

    pub fn into_result(mut self) -> Result<(), E> {
        if self.0.len() > 1 {
            return Err(E::several(self.0));
        }
        self.0.pop().map_or(Ok(()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_error::TestError;

    #[test]
    fn collected_failures_keep_their_order_and_a_single_one_stays_itself() -> Result<(), TestError>
    {
        let mut none = FailureList::<Error>::default();
        none.add(Ok(()));
        assert!(none.into_result().is_ok());
        let mut one = FailureList::default();
        one.add(Err(Error::DuplicateEffect(EffectId(1))));
        assert!(matches!(one.into_result(), Err(Error::DuplicateEffect(_))));
        let mut several = FailureList::default();
        several.push(Error::DuplicateEffect(EffectId(1)));
        several.push(Error::Several(vec![
            Error::DuplicateEffect(EffectId(2)),
            Error::DuplicateSourceFilter(SourceFilterId(3)),
        ]));
        let Err(Error::Several(errors)) = several.into_result() else {
            return Err(TestError::Unexpected("several failures"));
        };
        assert!(matches!(
            errors.as_slice(),
            [
                Error::DuplicateEffect(EffectId(1)),
                Error::DuplicateEffect(EffectId(2)),
                Error::DuplicateSourceFilter(SourceFilterId(3))
            ]
        ));
        Ok(())
    }

    #[test]
    fn several_errors_take_the_next_step_of_their_failures() {
        let failures = vec![
            Error::DuplicateSourceFilter(SourceFilterId(3)),
            Error::DuplicateEffect(EffectId(2)),
        ];
        let step = failures.next_step();
        assert_eq!(Error::Several(failures).next_step(), step);
    }
}
