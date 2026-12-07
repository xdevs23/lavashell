// SPDX-License-Identifier: GPL-3.0-only
use super::{CodeThresholds, ordered_key, value_of_key};

fn count_at_or_below(steps: &[f64], value: f64) -> Option<u8> {
    let reached = steps.iter().filter(|step| step.total_cmp(&value).is_le());
    u8::try_from(reached.count()).ok()
}

const SPOT_VALUES: [f64; 16] = [
    f64::NEG_INFINITY,
    f64::MIN,
    -1e300,
    -1.0,
    -f64::MIN_POSITIVE,
    -5e-324,
    -0.0,
    0.0,
    5e-324,
    f64::MIN_POSITIVE,
    0.25,
    0.5,
    1.0,
    3.0,
    f64::MAX,
    f64::INFINITY,
];

#[test]
fn bisection_finds_each_step_of_a_step_function_at_its_exact_value() -> Result<(), f64> {
    let steps = [-1e300, -1.0, -0.0, 0.0, 0.5, 3.0, f64::MAX, f64::INFINITY];
    let table = CodeThresholds::bisected(|value| count_at_or_below(&steps, value))?;
    assert_eq!(table.lowest, 0);
    let found: Vec<u64> = table.thresholds.iter().map(|step| step.to_bits()).collect();
    assert_eq!(found, steps.map(f64::to_bits));
    for value in SPOT_VALUES {
        for neighbour in [value.next_down(), value, value.next_up()] {
            assert_eq!(
                table.code(neighbour),
                count_at_or_below(&steps, neighbour),
                "{neighbour:e}"
            );
        }
    }
    Ok(())
}

#[test]
fn a_function_reaching_a_code_at_negative_infinity_starts_its_table_at_that_code() -> Result<(), f64>
{
    let table = CodeThresholds::bisected(|value| Some(7 + u8::from(value >= 0.25)))?;
    assert_eq!(table.lowest, 7);
    assert_eq!(table.thresholds, [0.25]);
    assert_eq!(table.code(f64::NEG_INFINITY), Some(7));
    assert_eq!(table.code(0.25_f64.next_down()), Some(7));
    assert_eq!(table.code(0.25), Some(8));
    assert_eq!(table.code(f64::INFINITY), Some(8));
    Ok(())
}

#[test]
fn a_constant_function_has_no_thresholds() -> Result<(), f64> {
    let table = CodeThresholds::bisected(|_| Some(u8::MAX))?;
    assert_eq!(table.thresholds, Vec::<f64>::new());
    for value in SPOT_VALUES {
        assert_eq!(table.code(value), Some(u8::MAX), "{value:e}");
    }
    Ok(())
}

#[test]
fn a_nan_has_no_code() -> Result<(), f64> {
    let table = CodeThresholds::bisected(|value| Some(u8::from(value >= 0.0)))?;
    for nan in [f64::NAN, -f64::NAN, f64::from_bits(0x7FF0_0000_0000_0001)] {
        assert_eq!(table.code(nan), None);
    }
    Ok(())
}

#[test]
fn a_value_without_a_code_fails_the_bisection_with_that_value() {
    let failed = CodeThresholds::bisected(|value| (value < f64::INFINITY).then_some(0));
    assert_eq!(failed.map(|table| table.thresholds), Err(f64::INFINITY));
}

#[test]
fn ordered_keys_follow_the_total_order_and_lead_back_to_their_values() {
    for pair in SPOT_VALUES.windows(2) {
        let [lower, higher] = [pair[0], pair[1]];
        assert!(
            ordered_key(lower) < ordered_key(higher),
            "{lower:e} {higher:e}"
        );
        for value in [lower, higher] {
            assert_eq!(value_of_key(ordered_key(value)).to_bits(), value.to_bits());
        }
    }
    assert_eq!(ordered_key(-0.0) + 1, ordered_key(0.0));
}
