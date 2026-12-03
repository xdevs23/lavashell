// SPDX-License-Identifier: GPL-3.0-only
fn shade_covered_program(fragment: Fragment) -> Shaded {
    let instance = instances[fragment.index];
    let source = run_program(program_position(fragment)) * instance.paint_x.w;
    return Shaded(vec4<f32>(coverage_of(instance, fragment)), source);
}

@fragment
fn fs_covered_program(fragment: Fragment) -> @location(0) vec4<f32> {
    let shaded = uncovered_discarded(shade_covered_program(fragment));
    return shaded.source * shaded.coverage;
}
