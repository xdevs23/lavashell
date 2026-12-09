// SPDX-License-Identifier: GPL-3.0-only

fn rows_times(rows: array<vec3<f32>, 3>, column: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(dot(rows[0], column), dot(rows[1], column), dot(rows[2], column));
}
