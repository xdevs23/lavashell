// SPDX-License-Identifier: GPL-3.0-only
fn shade_covered_program(fragment: IndexedFragment) -> Shaded {
    let coverage = covered_or_discarded(vec4<f32>(indexed_coverage(fragment)));
    return Shaded(coverage, run_program(program_position(fragment)) * fragment.offset_opacity_clip.z);
}

@fragment
fn fs_covered_program(fragment: IndexedFragment) -> @location(0) vec4<f32> {
    let shaded = shade_covered_program(fragment);
    return shaded.source * shaded.coverage;
}
