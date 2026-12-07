// SPDX-License-Identifier: GPL-3.0-only
use lavashell_enum_values::flag_set;
use lavashell_enum_values::{FlagSet, SubsetTable};
use std::fmt;

flag_set!(
    pub(crate) enum ShaderFeature in ShaderFeatures {
        Edges,
        Crossings,
        Paths,
        Clips,
        Shadow,
        Gradient,
        Fields,
    }
    pub(crate) const ALL;
);

flag_set!(
    pub(crate) enum MenuGroup in MenuGroups {
        Rects,
        Curves,
        Shadows,
        Gradients,
        Fields,
        Clipped,
        Full,
    }
    pub(crate) const ALL;
);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ShaderGroup(ShaderFeatures);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Partition {
    members: MenuGroups,
    menus: SubsetTable<ShaderFeatures, MenuGroup>,
}

impl ShaderFeature {
    const fn implied(self) -> Option<Self> {
        match self {
            Self::Paths => Some(Self::Crossings),
            Self::Crossings | Self::Clips | Self::Fields => Some(Self::Edges),
            Self::Edges | Self::Shadow | Self::Gradient => None,
        }
    }
}

impl ShaderFeatures {
    pub(crate) fn closed(self) -> Self {
        let implied = (self.iter())
            .filter_map(ShaderFeature::implied)
            .fold(self, Self::with);
        if implied == self {
            self
        } else {
            implied.closed()
        }
    }
}

impl ShaderGroup {
    pub(crate) fn full() -> Self {
        Self(ShaderFeatures::all())
    }

    pub(crate) const fn features(self) -> ShaderFeatures {
        self.0
    }

    pub(crate) fn serves(self, needs: ShaderFeatures) -> bool {
        needs.is_subset_of(self.0)
    }
}

impl fmt::Debug for ShaderGroup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl MenuGroup {
    pub(crate) fn group(self) -> ShaderGroup {
        use ShaderFeature::{Clips, Crossings, Edges, Fields, Gradient, Shadow};
        ShaderGroup(match self {
            Self::Rects => ShaderFeatures::default(),
            Self::Curves => ShaderFeatures::new([Edges]),
            Self::Shadows => ShaderFeatures::new([Edges, Shadow]),
            Self::Gradients => ShaderFeatures::new([Edges, Gradient]),
            Self::Fields => ShaderFeatures::new([Edges, Fields]),
            Self::Clipped => ShaderFeatures::new([Edges, Clips, Crossings]),
            Self::Full => ShaderFeatures::all(),
        })
    }

    const fn rank_from_the_smallest(self) -> u8 {
        match self {
            Self::Rects => 0,
            Self::Curves => 1,
            Self::Shadows => 2,
            Self::Gradients => 3,
            Self::Fields => 4,
            Self::Clipped => 5,
            Self::Full => 6,
        }
    }

    pub(crate) const fn code(self) -> u8 {
        match self {
            Self::Rects => 1,
            Self::Curves => 2,
            Self::Shadows => 3,
            Self::Gradients => 4,
            Self::Clipped => 5,
            Self::Full => 6,
            Self::Fields => 7,
        }
    }

    pub(crate) fn of_code(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|menu| menu.code() == code)
    }

    pub(crate) fn class_of(needs: ShaderFeatures) -> Self {
        (Self::ALL.into_iter())
            .filter(|menu| menu.group().serves(needs))
            .min_by_key(|menu| menu.rank_from_the_smallest())
            .unwrap_or(Self::Full)
    }
}

impl MenuGroups {
    pub(crate) fn partitions() -> impl Iterator<Item = Self> {
        Self::subsets().filter(|members| members.contains(MenuGroup::Full))
    }
}

impl Partition {
    pub(crate) fn full() -> Self {
        Self {
            members: MenuGroups::new([MenuGroup::Full]),
            menus: SubsetTable::filled(MenuGroup::Full),
        }
    }

    pub(crate) fn of(
        members: MenuGroups,
        cost: impl Fn(MenuGroup, ShaderFeatures) -> Option<u128>,
    ) -> Self {
        let mut partition = Self {
            members: members.with(MenuGroup::Full),
            ..Self::full()
        };
        for needs in ShaderFeatures::subsets() {
            let cheapest = (partition.members.iter())
                .filter(|menu| menu.group().serves(needs))
                .filter_map(|menu| Some((cost(menu, needs)?, menu.rank_from_the_smallest(), menu)))
                .min();
            if let Some((_cost, _rank, menu)) = cheapest {
                partition.menus[needs] = menu;
            }
        }
        partition
    }

    pub(crate) const fn members(&self) -> MenuGroups {
        self.members
    }

    pub(crate) fn menu_of(&self, needs: ShaderFeatures) -> MenuGroup {
        self.menus[needs]
    }

    pub(crate) fn group_of(&self, needs: ShaderFeatures) -> ShaderGroup {
        self.menu_of(needs).group()
    }
}

#[cfg(test)]
pub(crate) mod tests;
