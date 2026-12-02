// SPDX-License-Identifier: GPL-3.0-only
use super::frames::start_frame;
use super::*;
use crate::renderer_actor::{Rendered, RendererInput};
use crate::test_host::attachment;
use lavashell_core::panel::{
    AxisPlacement, ContentSize, ExclusiveZone, Extent, LayerLayout, LayerMargins, PanelGeometry,
};
use lavashell_core::prelude::Modifier;
use lavashell_core::reactive::State;
use lavashell_core::surface::SurfaceChange;
use lavashell_core::units::Dp;
use lavashell_platform::{Drawn, FrameOutcome, NoControl, SurfaceContents, SurfaceEvent};

const PANEL: SurfaceId = SurfaceId::numbered(0);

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

struct StatusPanel {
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
        renderer.send(RendererInput::Surface(attachment(PANEL, NoControl)))?;
        Ok(Self {
            views,
            layout,
            content,
            sequence: 0,
        })
    }

    fn configure(&mut self, width: Option<Dp>, height: Option<Dp>) -> TestResult {
        let configured = SurfaceEvent::Configured {
            width,
            height,
            token: None,
            window: None,
        };
        self.views.play([PlatformEvent::Surface(PANEL, configured)])
    }

    fn compositor_applies(&mut self, layout: LayerLayout, content: Size) -> TestResult {
        let applied = SurfaceEvent::PanelApplied(geometry(layout, content)?);
        self.views.play([PlatformEvent::Surface(PANEL, applied)])
    }

    fn show(&mut self, layout: LayerLayout, content: Size) {
        self.layout.set(layout);
        self.content.set(content);
    }

    fn present_frame(&mut self) -> TestResult {
        self.sequence += 1;
        compose_until_built(&mut self.views, self.sequence)?;
        let time = FrameTime {
            sequence: self.sequence,
            ..FrameTime::default()
        };
        start_frame(&mut self.views, FrameKind::Render, time)?;
        let scaled_viewport = (self.views.actor.surfaces.records())
            .open_scaled_viewport(PANEL)
            .ok_or(TestError::Missing("the scaled viewport of the panel"))?;
        let rendered = Rendered {
            surface: PANEL,
            time,
            scaled_viewport,
            drawn: Drawn::unmeasured(FrameOutcome::Shown),
            contents: SurfaceContents::Current,
            next_change: None,
            cpu_time: Ok(Duration::ZERO),
        };
        let report = ViewInput::Renderer(RendererOutput::Rendered(Box::new(rendered)));
        self.views.actor.handle(report)?;
        Ok(())
    }

    fn size(&self) -> Result<Size, TestError> {
        (self.views.actor.surfaces.records().open_viewport(PANEL))
            .map(|viewport| viewport.size)
            .ok_or(TestError::Missing("the viewport of the panel"))
    }

    fn geometry(&self) -> Option<SurfaceChange> {
        self.views.actor.surfaces.panel_geometry_change(PANEL)
    }

    fn view(&self) -> Result<&View, TestError> {
        (self.views.actor.surfaces.records().open_view(PANEL))
            .ok_or(TestError::Missing("the view of the panel"))
    }

    fn opened(&mut self) -> TestResult {
        self.configure(Some(174.dp()), Some(48.dp()))?;
        self.present_frame()
    }

    fn shown_in_the_bar(&mut self) -> TestResult {
        self.opened()?;
        self.show(bar_layout(), bar());
        self.present_frame()?;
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
fn a_panel_leaving_a_filled_axis_composes_at_the_size_it_requests_without_waiting_for_a_configure()
-> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.shown_in_the_bar()?;
    panel.show(pill_layout(), pill());
    panel.present_frame()?;
    assert_eq!(panel.size()?, pill());
    assert_eq!(panel.geometry(), requested(pill_layout(), pill())?);
    assert!(panel.views.actor.surfaces.records().is_configured(PANEL));
    Ok(())
}

#[test]
fn a_panel_entering_a_filled_axis_keeps_its_width_until_the_compositor_configures_it() -> TestResult
{
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(bar_layout(), bar());
    panel.present_frame()?;
    assert_eq!(panel.size()?, Size::new(174.dp(), 36.dp()));
    assert_eq!(panel.geometry(), requested(bar_layout(), bar())?);
    panel.configure(Some(2036.dp()), Some(36.dp()))?;
    assert_eq!(panel.size()?, Size::new(2036.dp(), 36.dp()));
    Ok(())
}

#[test]
fn a_configure_sent_for_an_earlier_layout_leaves_the_panel_at_its_request() -> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.shown_in_the_bar()?;
    panel.show(pill_layout(), pill());
    panel.present_frame()?;
    panel.configure(Some(2036.dp()), Some(36.dp()))?;
    assert_eq!(panel.size()?, pill());
    panel.configure(Some(174.dp()), Some(48.dp()))?;
    assert_eq!(panel.size()?, pill());
    Ok(())
}

#[test]
fn an_older_configure_arriving_after_the_panel_grew_leaves_it_at_its_grown_length() -> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(pill_layout(), grown());
    panel.present_frame()?;
    assert_eq!(panel.size()?, grown());
    panel.configure(Some(174.dp()), Some(48.dp()))?;
    assert_eq!(panel.size()?, grown());
    panel.configure(Some(300.dp()), Some(48.dp()))?;
    panel.compositor_applies(pill_layout(), grown())?;
    assert_eq!(panel.size()?, grown());
    assert_eq!(panel.geometry(), requested(pill_layout(), grown())?);
    Ok(())
}

#[test]
fn a_configure_arriving_between_a_grown_request_and_its_compose_leaves_the_compose_at_the_request()
-> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(pill_layout(), grown());
    let _requests_of_the_turn = panel.views.step([])?;
    panel.configure(Some(174.dp()), Some(48.dp()))?;
    panel.present_frame()?;
    assert_eq!(panel.size()?, grown());
    assert_eq!(panel.geometry(), requested(pill_layout(), grown())?);
    Ok(())
}

#[test]
fn a_length_the_compositor_caps_once_it_applied_the_grown_request_resizes_the_panel() -> TestResult
{
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(pill_layout(), grown());
    panel.present_frame()?;
    panel.configure(Some(250.dp()), Some(48.dp()))?;
    assert_eq!(panel.size()?, grown());
    panel.compositor_applies(pill_layout(), grown())?;
    assert_eq!(panel.size()?, Size::new(250.dp(), 48.dp()));
    assert!(panel.view()?.needs_visual_frame());
    Ok(())
}

#[test]
fn a_layout_change_alone_waits_for_a_frame_at_the_requested_size_instead_of_committing_the_old_buffer()
-> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(bar_layout(), pill());
    panel.present_frame()?;
    panel.configure(Some(2036.dp()), Some(48.dp()))?;
    panel.compositor_applies(bar_layout(), pill())?;
    panel.present_frame()?;
    panel.show(pill_layout(), pill());
    let _requests_of_the_turn = panel.views.step([])?;
    assert!(panel.view()?.needs_visual_frame());
    panel.present_frame()?;
    assert_eq!(panel.size()?, pill());
    assert_eq!(panel.geometry(), requested(pill_layout(), pill())?);
    Ok(())
}

#[test]
fn a_smaller_length_configured_along_an_axis_the_panel_sizes_itself_stays_until_the_request_changes()
-> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.configure(Some(160.dp()), Some(48.dp()))?;
    panel.present_frame()?;
    assert_eq!(panel.size()?, Size::new(160.dp(), 48.dp()));
    panel.show(pill_layout(), Size::new(180.dp(), 48.dp()));
    panel.present_frame()?;
    assert_eq!(panel.size()?, Size::new(180.dp(), 48.dp()));
    Ok(())
}

#[test]
fn a_configure_for_an_older_layout_arriving_after_the_newer_one_applied_caps_the_panel_until_the_next_configure()
-> TestResult {
    let mut panel = StatusPanel::open()?;
    panel.opened()?;
    panel.show(pill_layout(), grown());
    panel.present_frame()?;
    panel.compositor_applies(pill_layout(), grown())?;
    panel.configure(Some(174.dp()), Some(48.dp()))?;
    assert_eq!(panel.size()?, pill());
    panel.configure(Some(300.dp()), Some(48.dp()))?;
    assert_eq!(panel.size()?, grown());
    Ok(())
}
