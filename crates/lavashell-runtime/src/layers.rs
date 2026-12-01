// SPDX-License-Identifier: GPL-3.0-only
use crate::layer_surface::LayerSurface;
use crate::view_definition::ViewDefinition;
use lavashell_core::platform::PlatformFacts;
use lavashell_core::ui::Ui;
use lavashell_core::view::View;

pub struct Layer {
    surface: LayerSurface,
    views: ViewDefinition,
}

impl Layer {
    pub fn new(surface: LayerSurface, compose: impl FnMut(&mut Ui) + 'static) -> Self {
        Self {
            surface,
            views: ViewDefinition::new(compose),
        }
    }

    pub(crate) fn surface(&self) -> &LayerSurface {
        &self.surface
    }

    pub(crate) fn view(&self, platform: PlatformFacts) -> View {
        self.views.view(platform)
    }
}
