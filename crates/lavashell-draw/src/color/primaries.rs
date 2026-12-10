// SPDX-License-Identifier: GPL-3.0-only
use lavashell_enum_values::enum_with_values;

// https://www.itu.int/rec/R-REC-BT.709
const D65_WHITE: (f64, f64) = (0.3127, 0.3290);

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum ColorPrimaries {
        Srgb,
        DisplayP3,
        Rec2020,
    }

    pub const ALL;
}

impl ColorPrimaries {
    fn red_green_blue(self) -> [(f64, f64); 3] {
        match self {
            // https://www.itu.int/rec/R-REC-BT.709
            Self::Srgb => [(0.64, 0.33), (0.30, 0.60), (0.15, 0.06)],
            // https://www.color.org/chardata/rgb/DisplayP3.xalter
            Self::DisplayP3 => [(0.68, 0.32), (0.265, 0.69), (0.15, 0.06)],
            // https://www.itu.int/rec/R-REC-BT.2020
            Self::Rec2020 => [(0.708, 0.292), (0.170, 0.797), (0.131, 0.046)],
        }
    }

    #[must_use]
    pub fn rgb_to_xyz(self) -> GamutMatrix {
        let to_xyz = |(x, y): (f64, f64)| [x / y, 1.0, (1.0 - x - y) / y];
        let [red, green, blue] = self.red_green_blue().map(to_xyz);
        let primaries = GamutMatrix([
            [red[0], green[0], blue[0]],
            [red[1], green[1], blue[1]],
            [red[2], green[2], blue[2]],
        ]);
        let [sr, sg, sb] = primaries.invert().mul_vec(to_xyz(D65_WHITE));
        GamutMatrix(primaries.0.map(|[r, g, b]| [sr * r, sg * g, sb * b]))
    }

    #[must_use]
    pub fn to_primaries(self, destination: Self) -> GamutMatrix {
        destination.rgb_to_xyz().invert().mul_mat(self.rgb_to_xyz())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GamutMatrix([[f64; 3]; 3]);

impl GamutMatrix {
    #[must_use]
    pub const fn from_rows(rows: [[f64; 3]; 3]) -> Self {
        Self(rows)
    }

    #[must_use]
    pub const fn rows(self) -> [[f64; 3]; 3] {
        self.0
    }

    #[must_use]
    pub fn mul_vec(self, v: [f64; 3]) -> [f64; 3] {
        self.0
            .map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
    }

    #[must_use]
    pub fn mul_mat(self, rhs: Self) -> Self {
        Self(std::array::from_fn(|row| {
            std::array::from_fn(|column| {
                (0..3)
                    .map(|inner| self.0[row][inner] * rhs.0[inner][column])
                    .sum()
            })
        }))
    }

    fn invert(self) -> Self {
        let m = self.0;
        let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
        let c01 = -(m[1][0] * m[2][2] - m[1][2] * m[2][0]);
        let c02 = m[1][0] * m[2][1] - m[1][1] * m[2][0];
        let c10 = -(m[0][1] * m[2][2] - m[0][2] * m[2][1]);
        let c11 = m[0][0] * m[2][2] - m[0][2] * m[2][0];
        let c12 = -(m[0][0] * m[2][1] - m[0][1] * m[2][0]);
        let c20 = m[0][1] * m[1][2] - m[0][2] * m[1][1];
        let c21 = -(m[0][0] * m[1][2] - m[0][2] * m[1][0]);
        let c22 = m[0][0] * m[1][1] - m[0][1] * m[1][0];
        let inverse_determinant = 1.0 / (m[0][0] * c00 + m[0][1] * c01 + m[0][2] * c02);
        Self([
            [c00, c10, c20].map(|cell| cell * inverse_determinant),
            [c01, c11, c21].map(|cell| cell * inverse_determinant),
            [c02, c12, c22].map(|cell| cell * inverse_determinant),
        ])
    }
}
