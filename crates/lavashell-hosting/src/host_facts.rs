// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::platform::{COLOR_SCHEME, LAYOUT_DIRECTION, SCROLL_PHYSICS};
use lavashell_core::preferences::{CONTRAST, MOTION, REDUCED_TRANSPARENCY, TEXT_SCALING};
use lavashell_core::ui::Ui;
use lavashell_core::view::View;
use lavashell_hosting_protocol::HostFacts;

pub(crate) fn facts_at_graft(ui: &Ui) -> HostFacts {
    HostFacts {
        color_scheme: ui.local(&COLOR_SCHEME),
        motion: ui.local(&MOTION),
        text_scaling: ui.local(&TEXT_SCALING),
        layout_direction: ui.local(&LAYOUT_DIRECTION),
        scroll_physics: ui.local(&SCROLL_PHYSICS),
        contrast: ui.local(&CONTRAST),
        reduced_transparency: ui.local(&REDUCED_TRANSPARENCY),
    }
}

pub(crate) fn provide_host_facts(view: &View, facts: HostFacts) {
    view.provide(&COLOR_SCHEME, facts.color_scheme);
    view.provide(&MOTION, facts.motion);
    view.provide(&TEXT_SCALING, facts.text_scaling);
    view.provide(&LAYOUT_DIRECTION, facts.layout_direction);
    view.provide(&SCROLL_PHYSICS, facts.scroll_physics);
    view.provide(&CONTRAST, facts.contrast);
    view.provide(&REDUCED_TRANSPARENCY, facts.reduced_transparency);
}
