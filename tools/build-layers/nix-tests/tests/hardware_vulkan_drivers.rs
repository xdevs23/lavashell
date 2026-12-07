// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_nix_tests::evaluation::{NoArguments, evaluate};
use lavashell_nix_tests::fixture_error::FixtureError;
use lavashell_nix_tests::shell::bash;
use serde::Deserialize;
use std::process::Output;

const DRIVER_CHOICES: [&str; 4] = [
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_ADD_DRIVER_FILES",
    "VK_LOADER_DRIVERS_SELECT",
];
const DISABLED_DRIVERS: &str = "VK_LOADER_DRIVERS_DISABLE";
const CHOSEN_DRIVER: &str = "fixture_icd.json";
const EARLIER_DISABLED_DRIVER: &str = "earlier_icd.json";
const UNSET: i32 = 1;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HardwareVulkanDrivers {
    launcher_script: String,
}

fn software_rasterizer_manifest() -> String {
    format!("lvp_icd.{}.json", std::env::consts::ARCH)
}

fn disabled_drivers_seen_by_command(
    environment: &[(&str, &str)],
) -> Result<Option<String>, FixtureError> {
    let drivers: HardwareVulkanDrivers = evaluate("hardware-vulkan-drivers.nix", &NoArguments {})?;
    let path = std::env::var_os("PATH").ok_or(FixtureError::PathUnset)?;
    let output: Output = bash(&drivers.launcher_script)
        .args([
            "lavashell-hardware-vulkan-drivers",
            "printenv",
            DISABLED_DRIVERS,
        ])
        .env_clear()
        .env("PATH", path)
        .envs(environment.iter().copied())
        .output()?;
    if output.status.code() == Some(UNSET) {
        return Ok(None);
    }
    assert!(output.status.success());
    Ok(Some(
        String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_owned(),
    ))
}

#[test]
fn without_a_driver_choice_the_software_rasterizer_is_disabled() -> Result<(), FixtureError> {
    assert_eq!(
        disabled_drivers_seen_by_command(&[])?,
        Some(software_rasterizer_manifest())
    );
    Ok(())
}

#[test]
fn without_a_driver_choice_earlier_disabled_drivers_stay_disabled() -> Result<(), FixtureError> {
    assert_eq!(
        disabled_drivers_seen_by_command(&[(DISABLED_DRIVERS, EARLIER_DISABLED_DRIVER)])?,
        Some(format!(
            "{EARLIER_DISABLED_DRIVER},{}",
            software_rasterizer_manifest()
        ))
    );
    Ok(())
}

#[test]
fn each_driver_choice_leaves_the_disabled_drivers_untouched() -> Result<(), FixtureError> {
    for choice in DRIVER_CHOICES {
        assert_eq!(
            disabled_drivers_seen_by_command(&[(choice, CHOSEN_DRIVER)])?,
            None,
            "{choice}"
        );
        assert_eq!(
            disabled_drivers_seen_by_command(&[
                (choice, CHOSEN_DRIVER),
                (DISABLED_DRIVERS, EARLIER_DISABLED_DRIVER)
            ])?,
            Some(EARLIER_DISABLED_DRIVER.to_owned()),
            "{choice}"
        );
    }
    Ok(())
}
