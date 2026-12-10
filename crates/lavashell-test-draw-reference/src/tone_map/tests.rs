// SPDX-License-Identifier: GPL-3.0-only
use super::{apply_external_tone_map, map_bt2390_rgb};
use lavashell_draw::{
    ExternalToneMap, HDR_REFERENCE_WHITE_NITS, HLG_PEAK_IN_WORKING_UNITS, OutputColorSpace,
    OutputHeadroom, PQ_PEAK_IN_WORKING_UNITS, PositiveScalar, SampledTransfer, ToneMapping,
    TransferFunction,
};

fn working_of_nits(nits: f64) -> f64 {
    nits / HDR_REFERENCE_WHITE_NITS
}

fn map_peak(mapping: ToneMapping, peak: f64) -> f64 {
    map_bt2390_rgb(mapping, [peak, peak, peak])[0]
}

fn pq_mapping(target_peak: f64) -> Option<ToneMapping> {
    let headroom = OutputHeadroom::Bounded(PositiveScalar::new(target_peak).ok()?);
    match ExternalToneMap::for_surface(SampledTransfer::Pq, headroom) {
        ExternalToneMap::Bt2390(mapping) => Some(mapping),
        ExternalToneMap::None | ExternalToneMap::ExtendedLinear(_) => None,
    }
}

// https://www.itu.int/pub/R-REP-BT.2390
fn bt2390_hermite_e2(ks: f64, max_lum: f64, t: f64) -> f64 {
    let t2 = t * t;
    let t3 = t2 * t;
    let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
    let h10 = t3 - 2.0 * t2 + t;
    let h01 = -2.0 * t3 + 3.0 * t2;
    h00 * ks + h10 * (1.0 - ks) + h01 * max_lum
}

#[test]
fn pq_and_hlg_highlights_map_strictly_monotonically_into_sdr_headroom() {
    let pq_to_sdr =
        ExternalToneMap::for_surface(SampledTransfer::Pq, OutputColorSpace::SrgbRgba8.headroom());
    assert!(matches!(pq_to_sdr, ExternalToneMap::Bt2390(_)));
    if let ExternalToneMap::Bt2390(pq_to_sdr) = pq_to_sdr {
        let pq_nits = [0.0, 10.0, 100.0, 203.0, 500.0, 1000.0, 4000.0, 10_000.0];
        let mapped: Vec<f64> = (pq_nits.into_iter())
            .map(|nits| map_peak(pq_to_sdr, working_of_nits(nits)))
            .collect();
        for pair in mapped.windows(2) {
            assert!(
                pair[0] < pair[1],
                "PQ highlights did not stay strictly increasing: {mapped:?}"
            );
        }
        assert!((mapped[0] - 0.0).abs() <= f64::EPSILON);
        assert!((mapped[mapped.len() - 1] - 1.0).abs() < 1e-12);
    }

    let hlg_to_sdr =
        ExternalToneMap::for_surface(SampledTransfer::Hlg, OutputColorSpace::SrgbRgba8.headroom());
    assert!(matches!(hlg_to_sdr, ExternalToneMap::Bt2390(_)));
    if let ExternalToneMap::Bt2390(hlg_to_sdr) = hlg_to_sdr {
        let hlg_nits = [0.0, 50.0, 203.0, 500.0, 1000.0];
        let mapped_hlg: Vec<f64> = (hlg_nits.into_iter())
            .map(|nits| map_peak(hlg_to_sdr, working_of_nits(nits)))
            .collect();
        for pair in mapped_hlg.windows(2) {
            assert!(
                pair[0] < pair[1],
                "HLG highlights did not stay strictly increasing: {mapped_hlg:?}"
            );
        }
        assert!((mapped_hlg[mapped_hlg.len() - 1] - 1.0).abs() < 1e-12);
    }
}

#[test]
fn extended_linear_tone_map_preserves_hue_above_headroom_and_leaves_sdr_bit_identical() {
    let tone_map = ExternalToneMap::for_surface(
        SampledTransfer::Linear,
        OutputHeadroom::Bounded(PositiveScalar::ONE),
    );
    assert_eq!(
        apply_external_tone_map(tone_map, [5.0, 0.0, 0.0]),
        [1.0, 0.0, 0.0]
    );
    let orange = apply_external_tone_map(tone_map, [5.0, 2.0, 0.5]);
    assert!((orange[0] - 1.0).abs() < 1e-12);
    assert!((orange[1] - 0.4).abs() < 1e-12);
    assert!((orange[2] - 0.1).abs() < 1e-12);

    let sdr = [0.5, 0.25, 0.1];
    assert_eq!(
        apply_external_tone_map(tone_map, sdr).map(f64::to_bits),
        sdr.map(f64::to_bits)
    );
    let unit = [1.0, 0.5, 0.0];
    assert_eq!(
        apply_external_tone_map(tone_map, unit).map(f64::to_bits),
        unit.map(f64::to_bits)
    );
}

#[test]
fn tone_mapping_stays_bounded_and_preserves_chromatic_channel_ratios() {
    let mapping = pq_mapping(1.0);
    assert!(mapping.is_some());
    if let Some(mapping) = mapping {
        let chromatic = [12.0, 4.0, 1.5];
        let mapped = map_bt2390_rgb(mapping, chromatic);
        let peak = mapped[0].max(mapped[1]).max(mapped[2]);
        assert!(peak > 0.0 && peak <= 1.0, "{mapped:?}");
        let ratio_rg = chromatic[0] / chromatic[1];
        let ratio_gb = chromatic[1] / chromatic[2];
        assert!((mapped[0] / mapped[1] - ratio_rg).abs() < 1e-12);
        assert!((mapped[1] / mapped[2] - ratio_gb).abs() < 1e-12);

        let pure_blue = [0.0, 0.0, PQ_PEAK_IN_WORKING_UNITS];
        let mapped_blue = map_bt2390_rgb(mapping, pure_blue);
        assert!((mapped_blue[0] - 0.0).abs() <= f64::EPSILON);
        assert!((mapped_blue[1] - 0.0).abs() <= f64::EPSILON);
        assert!((mapped_blue[2] - 1.0).abs() < 1e-12);
    }
}

#[test]
fn tone_mapping_to_a_1000_nit_hdr_display_keeps_reference_white_exact_and_rolls_off_above() {
    let thousand_nit_headroom = working_of_nits(1000.0);
    let mapping = pq_mapping(thousand_nit_headroom);
    assert!(mapping.is_some());
    if let Some(mapping) = mapping {
        let reference_white = [1.0, 1.0, 1.0];
        assert_eq!(
            map_bt2390_rgb(mapping, reference_white).map(f64::to_bits),
            reference_white.map(f64::to_bits)
        );
        let levels = [203.0, 500.0, 1000.0, 4000.0, 10_000.0]
            .map(|nits| map_peak(mapping, working_of_nits(nits)));
        for pair in levels.windows(2) {
            assert!(pair[0] < pair[1], "{levels:?}");
        }
        assert!((levels[4] - thousand_nit_headroom).abs() < 1e-12);
    }
}

#[test]
fn tone_mapping_matches_the_bt2390_hermite_spline_basis_for_unclamped_and_clamped_knees() {
    for (target_peak, expect_clamped_knee) in [
        (0.05, true),
        (0.2, false),
        (1.0, false),
        (HLG_PEAK_IN_WORKING_UNITS, false),
    ] {
        let mapping = pq_mapping(target_peak);
        assert!(mapping.is_some(), "target_peak {target_peak}");
        if let Some(mapping) = mapping {
            let max_lum = mapping.normalized_target_peak();
            let ks = mapping.knee_start();
            if expect_clamped_knee {
                assert!(max_lum < 1.0 / 3.0, "expected max_lum < 1/3, got {max_lum}");
                assert!((ks - 0.0).abs() <= f64::EPSILON);
            } else {
                assert!(
                    max_lum >= 1.0 / 3.0,
                    "expected max_lum >= 1/3, got {max_lum}"
                );
                assert!((ks - (1.5 * max_lum - 0.5)).abs() < 1e-15);
            }

            let e_source = mapping.pq_source_peak();
            for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let e1 = ks + t * (1.0 - ks);
                let input_linear = TransferFunction::Pq.decode(e1 * e_source);
                let actual_linear = map_peak(mapping, input_linear);
                let expected_e2 = bt2390_hermite_e2(ks, max_lum, t);
                let expected_linear = TransferFunction::Pq.decode(expected_e2 * e_source);
                assert!(
                    (actual_linear - expected_linear).abs() < 1e-12 * target_peak.max(1.0),
                    "target_peak {target_peak}, t {t}: actual {actual_linear}, expected {expected_linear}"
                );
            }

            if !expect_clamped_knee {
                let mut previous = -1.0;
                for step in 0..=100 {
                    let encoded = f64::from(step) / 100.0;
                    let mapped = map_peak(mapping, TransferFunction::Pq.decode(encoded));
                    assert!(
                        mapped > previous && mapped <= target_peak + 1e-12,
                        "target_peak {target_peak}, step {step}: {previous} -> {mapped}"
                    );
                    previous = mapped;
                }
            }
        }
    }
}
