// SPDX-License-Identifier: GPL-3.0-only
fn shade_covered_program(fragment: Fragment) -> Shaded {
    let coverage = covered_or_discarded(vec4<f32>(coverage_of(fragment.index, fragment)));
    return Shaded(coverage, run_program(program_position(fragment)) * paint_opacity(fragment.index));
}

@fragment
fn fs_covered_program(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_covered_program(fragment);
    return shaded.source * shaded.coverage;
}
