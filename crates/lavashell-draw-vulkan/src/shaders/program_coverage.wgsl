// SPDX-License-Identifier: GPL-3.0-only
fn shade_covered_program(fragment: Fragment) -> Shaded {
    let instance = instance_at(fragment.index);
    let coverage = covered_or_discarded(vec4<f32>(coverage_of(instance, fragment)));
    return Shaded(coverage, run_program(program_position(fragment)) * instance.paint_x.w);
}

@fragment
fn fs_covered_program(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = shade_covered_program(fragment);
    return shaded.source * shaded.coverage;
}
