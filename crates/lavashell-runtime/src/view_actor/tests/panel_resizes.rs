// SPDX-License-Identifier: GPL-3.0-only
use super::frames::start_frame;
use super::*;
use crate::renderer_actor::{Rendered, RendererInput};
use crate::scheduler::{SchedulerInput, ViewState};
use crate::test_host::attachment;
use lavashell_core::panel::{
    AxisPlacement, ContentSize, ExclusiveZone, Extent, LayerLayout, LayerMargins, PanelGeometry,
};
use lavashell_core::prelude::Modifier;
use lavashell_core::reactive::State;
use lavashell_core::surface::{ConfigureToken, SurfaceChange};
use lavashell_core::units::{Dp, FiniteDp};
use lavashell_enum_values::enum_with_values;
use lavashell_platform::{CommitOutcome, Drawn, FrameOutcome, SurfaceContents, SurfaceEvent};
use lavashell_test_platform_stand_ins::NoControl;

fn pill() -> Size {
    Size::new(174.dp(), 48.dp())
}

fn grown() -> Size {
    Size::new(300.dp(), 48.dp())
}

fn bar() -> Size {
    Size::new(300.dp(), 36.dp())
}

fn pill_layout() -> LayerLayout {
    LayerLayout {
        margins: LayerMargins::default(),
        horizontal: AxisPlacement::End(Extent::Content),
        vertical: AxisPlacement::Start(Extent::Content),
        exclusive_zone: ExclusiveZone::IgnoreOthers,
    }
}

fn bar_layout() -> LayerLayout {
    LayerLayout {
        horizontal: AxisPlacement::Fill,
        ..pill_layout()
    }
}

fn geometry(layout: LayerLayout, content: Size) -> Result<PanelGeometry, TestError> {
    Ok(PanelGeometry::of(layout, ContentSize::try_from(content)?))
}

enum_with_values! {
    #[derive(Clone, Copy, Debug)]
    enum CompositorOrder {
        AppliesThenConfigures,
        ConfiguresThenApplies,
    }

    const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameFate {
    Drawn,
    Abandoned,
}

struct StatusPanel {
    surface: SurfaceId,
    views: Views,
    layout: State<LayerLayout>,
    content: State<Size>,
    sequence: u64,
}

impl StatusPanel {
    fn open() -> Result<Self, TestError> {
        let layout = State::new(pill_layout());
        let content = State::new(pill());
        let shown = content.clone();
        let surface = LayerSurface::new("status").layout_state(layout.clone());
        let layer = Layer::new(surface, move |ui| {
            let size = shown.get();
            ui.spacer(size.width, size.height, Modifier::new());
        });
        let views = views_of(vec![SurfaceSetup::Panel(layer)], Capability::ALL)?;
        let renderer = (views.actor.actors.renderer()).ok_or(TestError::Missing("the renderer"))?;
        let surface = surface_0()?;
        renderer.send(RendererInput::Surface(attachment(surface, NoControl)))?;
        Ok(Self {
            surface,
            views,
            layout,
            content,
            sequence: 0,
        })
    }

    fn configure(&mut self, width: Option<Dp>, height: Option<Dp>) -> TestResult {
        self.configure_as(width, height, ConfigureToken::default())
    }

    fn configure_with_token(
        &mut self,
        width: Option<Dp>,
        height: Option<Dp>,
    ) -> Result<ConfigureToken, TestError> {
        let token = ConfigureToken::default();
        self.configure_as(width, height, token.clone())?;
        Ok(token)
    }

    fn configure_as(
        &mut self,
        width: Option<Dp>,
        height: Option<Dp>,
        token: ConfigureToken,
    ) -> TestResult {
        let configured = SurfaceEvent::Configured {
            width,
            height,
            token: Some(token),
            window: None,
        };
        self.views
            .play([PlatformEvent::Surface(self.surface, configured)])
    }

    fn commit_state(&mut self, outcome: CommitOutcome) -> TestResult {
        let commit = SchedulerOutput::CommitState(self.surface);
        self.views.actor.handle(ViewInput::Scheduler(commit))?;
        self.views.actor.turn()?;
        self.take_until_committed(drop)?;
        let committed = RendererOutput::Committed(self.surface, outcome);
        self.views.actor.handle(ViewInput::Renderer(committed))?;
        self.views.actor.turn()?;
        Ok(())
    }

    fn build_state(&mut self) -> TestResult {
        self.views.play([])?;
        loop {
            let Arrival::Received(Received::Items(items)) = self
                .views
                .inputs
                .take_until(None)
                .map_err(ViewError::from)?
            else {
                return Err(TestError::Missing("the built state of the panel"));
            };
            if items.iter().any(|item| {
                matches!(
                    item,
                    ViewInput::Builder(BuilderReport::StateChanged { surface })
                        if *surface == self.surface
                )
            }) {
                return Ok(());
            }
        }
    }

    fn frames_wait(&self) -> bool {
        matches!(
            self.views.actor.surfaces.wanted_frame(
                self.surface,
                false,
                self.views.actor.clock.now()
            ),
            Some(SchedulerInput::Wants {
                view: ViewState::AwaitsCompositorLayout,
                ..
            })
        )
    }

    fn wants_frame(&self) -> bool {
        matches!(
            self.views.actor.surfaces.wanted_frame(
                self.surface,
                false,
                self.views.actor.clock.now()
            ),
            Some(SchedulerInput::Wants {
                view: ViewState::Changed,
                ..
            })
        )
    }

    fn acknowledges(&self, token: ConfigureToken) -> bool {
        let built = self.views.actor.actors.scene.built(self.surface);
        built.state.contains(&SurfaceChange::Configure(token))
    }

    fn compositor_applies(&mut self, layout: LayerLayout, content: Size) -> TestResult {
        let applied = SurfaceEvent::PanelApplied(geometry(layout, content)?);
        self.views
            .play([PlatformEvent::Surface(self.surface, applied)])
    }

    fn show(&mut self, layout: LayerLayout, content: Size) {
        self.layout.set(layout);
        self.content.set(content);
    }

    fn present_frame(&mut self) -> TestResult {
        assert_eq!(self.compose_and_render()?, FrameFate::Drawn);
        Ok(())
    }

    fn compose_and_render(&mut self) -> Result<FrameFate, TestError> {
        self.sequence += 1;
        compose_until_built(&mut self.views, self.sequence)?;
        let time = FrameTime {
            sequence: self.sequence,
            ..FrameTime::default()
        };
        start_frame(&mut self.views, FrameKind::Render, time)?;
        if self.fate(time)? == FrameFate::Abandoned {
            return Ok(FrameFate::Abandoned);
        }
        let scaled_viewport = (self.views.actor.surfaces.records())
            .open_scaled_viewport(self.surface)
            .ok_or(TestError::Missing("the scaled viewport of the panel"))?;
        let rendered = Rendered {
            surface: self.surface,
            time,
            scaled_viewport,
            drawn: Drawn::unmeasured(FrameOutcome::Shown),
            contents: SurfaceContents::Current,
            next_change: None,
            cpu_time: Ok(Duration::ZERO),
        };
        let report = ViewInput::Renderer(RendererOutput::Rendered(Box::new(rendered)));
        self.views.actor.handle(report)?;
        Ok(FrameFate::Drawn)
    }

    fn fate(&mut self, time: FrameTime) -> Result<FrameFate, TestError> {
        let renderer =
            (self.views.actor.actors.renderer()).ok_or(TestError::Missing("the renderer"))?;
        let built = self.views.actor.actors.scene.built(self.surface);
        renderer.send(RendererInput::CommitState {
            surface: self.surface,
            built,
        })?;
        let mut fate = FrameFate::Abandoned;
        self.take_until_committed(|item| {
            if matches!(
                item,
                ViewInput::Renderer(RendererOutput::Rendered(frame))
                    if frame.time.sequence == time.sequence
            ) {
                fate = FrameFate::Drawn;
            }
        })?;
        Ok(fate)
    }

    fn take_until_committed(&mut self, mut arrived: impl FnMut(ViewInput)) -> TestResult {
        loop {
            let Arrival::Received(Received::Items(items)) = self
                .views
                .inputs
                .take_until(None)
                .map_err(ViewError::from)?
            else {
                return Err(TestError::Missing("the reply of the renderer"));
            };
            for item in items {
                if matches!(
                    item,
                    ViewInput::Renderer(RendererOutput::Committed(surface, _))
                        if surface == self.surface
                ) {
                    return Ok(());
                }
                arrived(item);
            }
        }
    }

    fn size(&self) -> Result<Size, TestError> {
        (self
            .views
            .actor
            .surfaces
            .records()
            .open_viewport(self.surface))
        .map(|viewport| viewport.size)
        .ok_or(TestError::Missing("the viewport of the panel"))
    }

    fn geometry(&self) -> Option<SurfaceChange> {
        self.views
            .actor
            .surfaces
            .panel_geometry_change(self.surface)
    }

    fn view(&self) -> Result<&View, TestError> {
        (self.views.actor.surfaces.records().open_view(self.surface))
            .ok_or(TestError::Missing("the view of the panel"))
    }

    fn opened(&mut self) -> TestResult {
        self.configure(Some(174.dp()), Some(48.dp()))?;
        self.present_frame()
    }

    fn shown_in_the_bar(&mut self) -> TestResult {
        self.opened()?;
        self.show(bar_layout(), bar());
        assert_eq!(self.compose_and_render()?, FrameFate::Abandoned);
        self.commit_state(CommitOutcome::Committed)?;
        self.configure(Some(2036.dp()), Some(36.dp()))?;
        self.compositor_applies(bar_layout(), bar())?;
        self.present_frame()?;
        assert_eq!(self.size()?, Size::new(2036.dp(), 36.dp()));
        Ok(())
    }
}

fn requested(layout: LayerLayout, content: Size) -> Result<Option<SurfaceChange>, TestError> {
    Ok(Some(SurfaceChange::Panel(geometry(layout, content)?)))
}

#[test]
fn a_panel_leaving_a_filled_axis_draws_no_frame_until_the_compositor_applies_the_requested_layout()
-> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.shown_in_the_bar()?;
    panel.show(pill_layout(), pill());
    assert_eq!(panel.compose_and_render()?, FrameFate::Abandoned);
    assert_eq!(panel.size()?, Size::new(2036.dp(), 36.dp()));
    assert_eq!(panel.geometry(), requested(pill_layout(), pill())?);
    assert!(panel.frames_wait());
    panel.commit_state(CommitOutcome::Committed)?;
    let configured = panel.configure_with_token(Some(174.dp()), Some(48.dp()))?;
    assert!(panel.frames_wait());
    panel.compositor_applies(pill_layout(), pill())?;
    assert!(!panel.frames_wait());
    panel.present_frame()?;
    assert_eq!(panel.size()?, pill());
    assert!(panel.acknowledges(configured));
    Ok(())
}

#[test]
fn a_panel_entering_a_filled_axis_draws_no_frame_until_the_compositor_applies_the_requested_layout()
-> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(bar_layout(), bar());
    assert_eq!(panel.compose_and_render()?, FrameFate::Abandoned);
    assert_eq!(panel.size()?, pill());
    assert_eq!(panel.geometry(), requested(bar_layout(), bar())?);
    panel.commit_state(CommitOutcome::Committed)?;
    let configured = panel.configure_with_token(Some(2036.dp()), Some(36.dp()))?;
    assert!(panel.frames_wait());
    assert_eq!(panel.compose_and_render()?, FrameFate::Abandoned);
    assert!(!panel.acknowledges(configured.clone()));
    panel.compositor_applies(bar_layout(), bar())?;
    panel.present_frame()?;
    assert_eq!(panel.size()?, Size::new(2036.dp(), 36.dp()));
    assert!(panel.acknowledges(configured));
    Ok(())
}

#[test]
fn a_configure_for_a_request_the_content_outgrew_meanwhile_is_answered_by_no_frame() -> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(pill_layout(), grown());
    assert_eq!(panel.compose_and_render()?, FrameFate::Abandoned);
    panel.commit_state(CommitOutcome::Committed)?;
    panel.content.set(pill());
    let outgrown = panel.configure_with_token(Some(300.dp()), Some(48.dp()))?;
    panel.compositor_applies(pill_layout(), grown())?;
    assert_eq!(panel.compose_and_render()?, FrameFate::Abandoned);
    assert!(!panel.acknowledges(outgrown));
    panel.commit_state(CommitOutcome::Committed)?;
    let answered = panel.configure_with_token(Some(174.dp()), Some(48.dp()))?;
    panel.compositor_applies(pill_layout(), pill())?;
    panel.present_frame()?;
    assert_eq!(panel.size()?, pill());
    assert!(panel.acknowledges(answered));
    Ok(())
}

#[test]
fn a_layout_the_compositor_applies_without_a_configure_lets_frames_through_at_the_size_it_answered_last()
-> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    let mut moved = pill_layout();
    moved.margins.right = FiniteDp::try_new(8.dp())?;
    panel.layout.set(moved);
    panel.build_state()?;
    assert!(panel.frames_wait());
    panel.commit_state(CommitOutcome::Committed)?;
    panel.compositor_applies(moved, pill())?;
    assert!(!panel.frames_wait());
    assert_eq!(panel.size()?, pill());
    Ok(())
}

#[test]
fn a_state_commit_that_awaits_a_frame_lets_one_frame_through_while_the_layout_waits() -> TestResult
{
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(bar_layout(), bar());
    assert_eq!(panel.compose_and_render()?, FrameFate::Abandoned);
    panel.commit_state(CommitOutcome::AwaitsFrame)?;
    assert!(!panel.frames_wait());
    panel.present_frame()?;
    assert_eq!(panel.size()?, pill());
    assert!(panel.frames_wait());
    Ok(())
}

#[test]
fn a_grown_request_takes_the_length_of_the_configure_that_answers_it() -> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(pill_layout(), grown());
    assert_eq!(panel.compose_and_render()?, FrameFate::Abandoned);
    assert_eq!(panel.size()?, pill());
    panel.commit_state(CommitOutcome::Committed)?;
    panel.configure(Some(300.dp()), Some(48.dp()))?;
    panel.compositor_applies(pill_layout(), grown())?;
    panel.present_frame()?;
    assert_eq!(panel.size()?, grown());
    assert_eq!(panel.geometry(), requested(pill_layout(), grown())?);
    Ok(())
}

#[test]
fn a_frame_composed_for_a_grown_request_after_a_configure_for_the_old_one_is_not_drawn()
-> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(pill_layout(), grown());
    panel.views.play([])?;
    panel.configure(Some(174.dp()), Some(48.dp()))?;
    assert_eq!(panel.compose_and_render()?, FrameFate::Abandoned);
    assert_eq!(panel.size()?, pill());
    assert_eq!(panel.geometry(), requested(pill_layout(), grown())?);
    Ok(())
}

#[test]
fn a_length_the_compositor_caps_below_a_grown_request_sizes_the_frame_after_the_request_applies()
-> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(pill_layout(), grown());
    assert_eq!(panel.compose_and_render()?, FrameFate::Abandoned);
    panel.commit_state(CommitOutcome::Committed)?;
    panel.configure(Some(250.dp()), Some(48.dp()))?;
    assert!(panel.frames_wait());
    panel.compositor_applies(pill_layout(), grown())?;
    panel.present_frame()?;
    assert_eq!(panel.size()?, Size::new(250.dp(), 48.dp()));
    Ok(())
}

#[test]
fn a_layout_change_alone_commits_without_a_frame_and_the_frame_at_the_configured_size_follows()
-> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(bar_layout(), pill());
    assert_eq!(panel.compose_and_render()?, FrameFate::Abandoned);
    panel.commit_state(CommitOutcome::Committed)?;
    panel.configure(Some(2036.dp()), Some(48.dp()))?;
    panel.compositor_applies(bar_layout(), pill())?;
    panel.present_frame()?;
    panel.layout.set(pill_layout());
    panel.build_state()?;
    assert!(!panel.view()?.needs_visual_frame());
    assert!(panel.frames_wait());
    assert_eq!(panel.size()?, Size::new(2036.dp(), 48.dp()));
    assert_eq!(panel.geometry(), requested(pill_layout(), pill())?);
    panel.commit_state(CommitOutcome::Committed)?;
    panel.configure(Some(174.dp()), Some(48.dp()))?;
    panel.compositor_applies(pill_layout(), pill())?;
    assert!(panel.view()?.needs_visual_frame());
    panel.present_frame()?;
    assert_eq!(panel.size()?, pill());
    Ok(())
}

#[test]
fn a_smaller_length_configured_along_an_axis_the_panel_sizes_itself_stays_until_the_compositor_configures_a_changed_request()
-> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.configure(Some(160.dp()), Some(48.dp()))?;
    panel.present_frame()?;
    assert_eq!(panel.size()?, Size::new(160.dp(), 48.dp()));
    panel.show(pill_layout(), Size::new(180.dp(), 48.dp()));
    assert_eq!(panel.compose_and_render()?, FrameFate::Abandoned);
    assert_eq!(panel.size()?, Size::new(160.dp(), 48.dp()));
    panel.commit_state(CommitOutcome::Committed)?;
    panel.configure(Some(180.dp()), Some(48.dp()))?;
    panel.compositor_applies(pill_layout(), Size::new(180.dp(), 48.dp()))?;
    assert_eq!(panel.size()?, Size::new(180.dp(), 48.dp()));
    Ok(())
}

#[test]
fn a_configure_for_an_older_layout_arriving_after_the_newer_one_applied_caps_the_panel_until_the_next_configure()
-> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(pill_layout(), grown());
    assert_eq!(panel.compose_and_render()?, FrameFate::Abandoned);
    panel.commit_state(CommitOutcome::Committed)?;
    panel.compositor_applies(pill_layout(), grown())?;
    panel.configure(Some(174.dp()), Some(48.dp()))?;
    assert_eq!(panel.size()?, pill());
    panel.configure(Some(300.dp()), Some(48.dp()))?;
    assert_eq!(panel.size()?, grown());
    Ok(())
}

#[test]
fn a_panel_leaving_a_filled_bar_for_a_taller_pill_takes_the_requested_height_in_either_compositor_order()
-> TestResult {
    for order in CompositorOrder::ALL {
        let mut panel = StatusPanel::open()?;
        panel.shown_in_the_bar()?;
        panel.show(pill_layout(), pill());
        assert_eq!(panel.compose_and_render()?, FrameFate::Abandoned);
        panel.commit_state(CommitOutcome::Committed)?;
        let configured = match order {
            CompositorOrder::AppliesThenConfigures => {
                panel.compositor_applies(pill_layout(), pill())?;
                assert_eq!(panel.size()?, pill(), "{order:?}");
                panel.configure_with_token(Some(174.dp()), Some(48.dp()))?
            }
            CompositorOrder::ConfiguresThenApplies => {
                let configured = panel.configure_with_token(Some(174.dp()), Some(48.dp()))?;
                panel.compositor_applies(pill_layout(), pill())?;
                configured
            }
        };
        panel.present_frame()?;
        assert_eq!(panel.size()?, pill(), "{order:?}");
        assert!(panel.acknowledges(configured), "{order:?}");
    }
    Ok(())
}

#[test]
fn a_configure_answered_without_a_size_change_draws_the_frame_that_acknowledges_it() -> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    let mut moved = pill_layout();
    moved.margins.right = FiniteDp::try_new(8.dp())?;
    panel.layout.set(moved);
    panel.build_state()?;
    panel.commit_state(CommitOutcome::AwaitsFrame)?;
    let configured = panel.configure_with_token(Some(174.dp()), Some(48.dp()))?;
    panel.present_frame()?;
    assert!(!panel.acknowledges(configured.clone()));
    panel.compositor_applies(moved, pill())?;
    assert_eq!(panel.size()?, pill());
    assert!(panel.wants_frame());
    panel.present_frame()?;
    assert!(panel.acknowledges(configured));
    assert!(!panel.wants_frame());
    Ok(())
}
