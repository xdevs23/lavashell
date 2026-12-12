// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn timed_display_ready_targets_expected_presentation_and_reanchors_on_refresh_change_or_window_loss()
-> TestResult {
    let mut script = Script::opened(Redraw::Continuous)?;
    let refresh = Duration::from_millis(10);
    assert!(script.at(0, output_refresh(Some(refresh))?).is_empty());
    let first = script.drawn_at(100, wants(ViewState::Changed, None)?)?;
    assert!(script.at(102, shown(first, ms(2))?).is_empty());
    assert!(
        script
            .at(103, wants(ViewState::Unchanged, None)?)
            .is_empty()
    );
    let second = script.compose_at(
        111,
        SchedulerInput::Timing(TimingEvent::DisplayReadyAt {
            surface: window()?,
            timing: lavashell_platform::DisplayFrameTiming {
                frame_time: ms(108),
                expected_presentation: Some(ms(130)),
            },
        }),
    )?;
    assert_eq!(second.presentation, ms(130));
    let built_second = script.render_at(112, built(second.sequence)?)?;
    assert!(script.at(113, shown(built_second, ms(2))?).is_empty());
    assert!(
        script
            .at(114, wants(ViewState::Unchanged, None)?)
            .is_empty()
    );
    let reported = script.at(115, presented(first, Some(ms(112)), Some(refresh))?);
    assert_eq!(reported.len(), 1);
    let third = script.compose_at(
        123,
        SchedulerInput::Timing(TimingEvent::DisplayReadyAt {
            surface: window()?,
            timing: lavashell_platform::DisplayFrameTiming {
                frame_time: ms(120),
                expected_presentation: Some(ms(140)),
            },
        }),
    )?;
    assert_eq!(third.presentation, ms(142));
    let built_third = script.render_at(124, built(third.sequence)?)?;
    assert!(script.at(125, shown(built_third, ms(2))?).is_empty());
    assert!(
        script
            .at(126, wants(ViewState::Unchanged, None)?)
            .is_empty()
    );
    let slower = Duration::from_millis(16);
    assert!(script.at(130, output_refresh(Some(slower))?).is_empty());
    let fourth = script.compose_at(
        135,
        SchedulerInput::Timing(TimingEvent::DisplayReadyAt {
            surface: window()?,
            timing: lavashell_platform::DisplayFrameTiming {
                frame_time: ms(132),
                expected_presentation: Some(ms(164)),
            },
        }),
    )?;
    assert_eq!(fourth.presentation, ms(164));
    assert!(
        script
            .at(140, SchedulerInput::WindowLost(window()?))
            .is_empty()
    );
    assert!(
        script
            .at(
                170,
                SchedulerInput::Timing(TimingEvent::DisplayReadyAt {
                    surface: window()?,
                    timing: lavashell_platform::DisplayFrameTiming {
                        frame_time: ms(168),
                        expected_presentation: Some(ms(200)),
                    },
                }),
            )
            .is_empty()
    );
    let resumed = script.compose_at(171, wants(ViewState::Changed, None)?)?;
    assert_eq!(resumed.presentation, ms(200));
    Ok(())
}
