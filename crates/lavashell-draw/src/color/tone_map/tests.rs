// SPDX-License-Identifier: GPL-3.0-only
use super::ToneMapping;
use crate::color::{HLG_PEAK_IN_WORKING_UNITS, OutputColorSpace, PQ_PEAK_IN_WORKING_UNITS};
use crate::external_color::{ExternalToneMap, SampledTransfer};
use crate::scalar::PositiveScalar;

#[test]
fn external_tone_map_selects_bt2390_extended_linear_or_none_from_transfer_and_headroom() {
    for sdr_space in [
        OutputColorSpace::SrgbRgba8,
        OutputColorSpace::SrgbRgba8EncodedOnWrite,
        OutputColorSpace::DisplayP3Rgba8,
    ] {
        assert_eq!(
            ExternalToneMap::for_surface(SampledTransfer::Srgb, sdr_space.headroom()),
            ExternalToneMap::None
        );
        assert_eq!(
            ExternalToneMap::for_surface(SampledTransfer::Linear, sdr_space.headroom()),
            ExternalToneMap::ExtendedLinear(PositiveScalar::ONE)
        );
        assert!(matches!(
            ExternalToneMap::for_surface(SampledTransfer::Pq, sdr_space.headroom()),
            ExternalToneMap::Bt2390(_)
        ));
        assert!(matches!(
            ExternalToneMap::for_surface(SampledTransfer::Hlg, sdr_space.headroom()),
            ExternalToneMap::Bt2390(_)
        ));
    }

    for transfer in SampledTransfer::ALL {
        assert_eq!(
            ExternalToneMap::for_surface(transfer, OutputColorSpace::WorkingRgba16F.headroom()),
            ExternalToneMap::None
        );
        assert_eq!(
            ExternalToneMap::for_surface(transfer, OutputColorSpace::ScRgbRgba16F.headroom()),
            ExternalToneMap::None
        );
    }

    let hdr10 = OutputColorSpace::Rec2020PqRgb10A2.headroom();
    assert_eq!(
        ExternalToneMap::for_surface(SampledTransfer::Srgb, hdr10),
        ExternalToneMap::None
    );
    assert_eq!(
        ExternalToneMap::for_surface(SampledTransfer::Pq, hdr10),
        ExternalToneMap::None
    );
    assert_eq!(
        ExternalToneMap::for_surface(SampledTransfer::Hlg, hdr10),
        ExternalToneMap::None
    );
    assert!(matches!(
        ExternalToneMap::for_surface(SampledTransfer::Linear, hdr10),
        ExternalToneMap::ExtendedLinear(peak) if (peak.get() - PQ_PEAK_IN_WORKING_UNITS).abs() <= f64::EPSILON
    ));
}

#[test]
fn tone_mapping_derives_clamped_and_unclamped_knees_and_rejects_non_compressing_peaks() {
    assert_eq!(ToneMapping::between(f64::NAN, 1.0), None);
    assert_eq!(ToneMapping::between(10.0, f64::INFINITY), None);
    assert_eq!(ToneMapping::between(10.0, 0.0), None);
    assert_eq!(ToneMapping::between(10.0, -1.0), None);
    assert_eq!(ToneMapping::between(1.0, 1.0), None);
    assert_eq!(ToneMapping::between(1.0, 2.0), None);

    for (target_peak, expect_clamped_knee) in [
        (0.05, true),
        (0.2, false),
        (1.0, false),
        (HLG_PEAK_IN_WORKING_UNITS, false),
    ] {
        let mapping = ToneMapping::between(PQ_PEAK_IN_WORKING_UNITS, target_peak);
        assert!(mapping.is_some(), "target_peak {target_peak}");
        if let Some(mapping) = mapping {
            assert!((mapping.target_peak() - target_peak).abs() <= f64::EPSILON);
            assert!((mapping.pq_source_peak() - 1.0).abs() <= f64::EPSILON);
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
        }
    }
}
