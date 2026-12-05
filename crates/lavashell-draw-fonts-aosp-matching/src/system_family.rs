// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw_fonts::{FaceWeight, GenericFamily};

const SANS_SERIF: &str = GenericFamily::SansSerif.name();
const SANS_SERIF_CONDENSED: &str = "sans-serif-condensed";
const SERIF: &str = GenericFamily::Serif.name();
const SOURCE_SANS_PRO: &str = "source-sans-pro";

pub(crate) struct SystemFamily<'n> {
    pub name: &'n str,
    pub weight: Option<FaceWeight>,
}

struct WeightAlias {
    name: &'static str,
    family: &'static str,
    weight: FaceWeight,
}

// https://github.com/aosp-mirror/platform_frameworks_base/blob/1cdfff555f4a21f71ccc978290e2e212e2f8b168/data/fonts/alias.json
const WEIGHT_ALIASES: [WeightAlias; 8] = [
    WeightAlias {
        name: "sans-serif-thin",
        family: SANS_SERIF,
        weight: FaceWeight::new(100.0),
    },
    WeightAlias {
        name: "sans-serif-light",
        family: SANS_SERIF,
        weight: FaceWeight::new(300.0),
    },
    WeightAlias {
        name: "sans-serif-medium",
        family: SANS_SERIF,
        weight: FaceWeight::MEDIUM,
    },
    WeightAlias {
        name: "sans-serif-black",
        family: SANS_SERIF,
        weight: FaceWeight::new(900.0),
    },
    WeightAlias {
        name: "sans-serif-condensed-light",
        family: SANS_SERIF_CONDENSED,
        weight: FaceWeight::new(300.0),
    },
    WeightAlias {
        name: "sans-serif-condensed-medium",
        family: SANS_SERIF_CONDENSED,
        weight: FaceWeight::MEDIUM,
    },
    WeightAlias {
        name: "serif-bold",
        family: SERIF,
        weight: FaceWeight::BOLD,
    },
    WeightAlias {
        name: "source-sans-pro-semi-bold",
        family: SOURCE_SANS_PRO,
        weight: FaceWeight::new(600.0),
    },
];

pub(crate) fn system_family(requested: &str) -> SystemFamily<'_> {
    match WEIGHT_ALIASES.iter().find(|alias| alias.name == requested) {
        Some(alias) => SystemFamily {
            name: alias.family,
            weight: Some(alias.weight),
        },
        None => SystemFamily {
            name: requested
                .parse()
                .map_or(requested, |generic| serving_family(generic).name()),
            weight: None,
        },
    }
}

fn serving_family(generic: GenericFamily) -> GenericFamily {
    match generic {
        GenericFamily::SystemUi | GenericFamily::UiSansSerif => GenericFamily::SansSerif,
        GenericFamily::UiSerif => GenericFamily::Serif,
        GenericFamily::UiMonospace => GenericFamily::Monospace,
        GenericFamily::Serif
        | GenericFamily::SansSerif
        | GenericFamily::Monospace
        | GenericFamily::Cursive
        | GenericFamily::Fantasy
        | GenericFamily::UiRounded
        | GenericFamily::Emoji
        | GenericFamily::Math
        | GenericFamily::FangSong => generic,
    }
}
