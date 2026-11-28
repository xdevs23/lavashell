// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw_fonts::{AxisSetting, FaceId, FontFace, FontInstance};
use skia_safe::font_arguments::{VariationPosition, variation_position::Coordinate};
use skia_safe::textlayout::TypefaceFontProvider;
use skia_safe::{Data, FontArguments, FontMgr, FourByteTag, Typeface};
use std::collections::HashMap;

pub(super) struct SkiaFaces {
    decoder: FontMgr,
    provider: TypefaceFontProvider,
    families: HashMap<FaceId, Option<String>>,
}

impl SkiaFaces {
    pub fn new(decoder: FontMgr) -> Self {
        Self {
            decoder,
            provider: TypefaceFontProvider::new(),
            families: HashMap::new(),
        }
    }

    pub fn decodes(&self, face: &FontFace) -> bool {
        self.typeface(face).is_some()
    }

    pub fn manager(&self) -> FontMgr {
        self.provider.clone().into()
    }

    pub fn family_of(&mut self, instance: &FontInstance) -> Option<String> {
        if let Some(family) = self.families.get(&instance.id()) {
            return family.clone();
        }
        let family = self.typeface(instance.face()).map(|typeface| {
            let family = self.families.len().to_string();
            let _faces_registered_under_the_family = self
                .provider
                .register_typeface(typeface, Some(family.as_str()));
            family
        });
        let _no_family_was_registered_for_the_face =
            self.families.insert(instance.id(), family.clone());
        family
    }

    fn typeface(&self, face: &FontFace) -> Option<Typeface> {
        self.decoder
            .new_from_data(Data::new_copy(face.data()), face.index())
    }
}

pub(crate) fn with_location_arguments<R>(
    location: &[AxisSetting],
    use_arguments: impl FnOnce(&FontArguments) -> R,
) -> R {
    let coordinates: Vec<_> = (location.iter())
        .map(|setting| Coordinate {
            axis: FourByteTag::new(u32::from_be_bytes(setting.axis.0)),
            value: setting.value,
        })
        .collect();
    let position = VariationPosition {
        coordinates: &coordinates,
    };
    use_arguments(&FontArguments::new().set_variation_design_position(position))
}
