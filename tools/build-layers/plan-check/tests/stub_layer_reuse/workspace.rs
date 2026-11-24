// SPDX-License-Identifier: GPL-3.0-only
pub const WORKSPACE: &[(&str, &str)] = &[
    (
        "Cargo.toml",
        "[workspace]\nmembers = [\"planning\", \"reusing\", \"recompiling\", \"widening\", \"building\", \"extending\", \"doubling\"]\nresolver = \"3\"\n",
    ),
    (
        ".cargo/config.toml",
        concat!(
            "[source.crates-io]\nreplace-with = \"fixture-vendor\"\n",
            "[source.fixture-vendor]\ndirectory = \"vendor\"\n",
        ),
    ),
    (
        "vendor/planned/Cargo.toml",
        concat!(
            "[package]\nname = \"planned\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[features]\nunplanned = []\n",
            "[dependencies]\nshared = \"0.1.0\"\n",
        ),
    ),
    (
        "vendor/planned/.cargo-checksum.json",
        "{\"files\":{},\"package\":null}",
    ),
    (
        "vendor/planned/build.rs",
        "fn main() {\n    println!(\"cargo::rerun-if-env-changed=PLANNED_BUILD_SETTING\");\n}\n",
    ),
    ("vendor/planned/src/lib.rs", ""),
    (
        "vendor/shared/Cargo.toml",
        concat!(
            "[package]\nname = \"shared\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[features]\nwidened = []\n",
        ),
    ),
    (
        "vendor/shared/.cargo-checksum.json",
        "{\"files\":{},\"package\":null}",
    ),
    ("vendor/shared/src/lib.rs", ""),
    (
        "planning/Cargo.toml",
        concat!(
            "[package]\nname = \"planning\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[dependencies]\nplanned = \"0.1.0\"\n",
        ),
    ),
    ("planning/src/lib.rs", ""),
    (
        "reusing/Cargo.toml",
        concat!(
            "[package]\nname = \"reusing\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[dependencies]\nplanned = \"0.1.0\"\n",
        ),
    ),
    ("reusing/src/lib.rs", ""),
    (
        "recompiling/Cargo.toml",
        concat!(
            "[package]\nname = \"recompiling\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[dependencies]\nplanned = { version = \"0.1.0\", features = [\"unplanned\"] }\n",
        ),
    ),
    ("recompiling/src/lib.rs", ""),
    (
        "widening/Cargo.toml",
        concat!(
            "[package]\nname = \"widening\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[dependencies]\nplanned = \"0.1.0\"\n",
            "shared = { version = \"0.1.0\", features = [\"widened\"] }\n",
        ),
    ),
    ("widening/src/lib.rs", ""),
    (
        "building/Cargo.toml",
        concat!(
            "[package]\nname = \"building\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[build-dependencies]\nplanned = \"0.1.0\"\n",
        ),
    ),
    ("building/build.rs", "fn main() {}\n"),
    ("building/src/lib.rs", ""),
    (
        "extending/Cargo.toml",
        concat!(
            "[package]\nname = \"extending\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[dependencies]\nplanned = \"0.1.0\"\n",
            "[build-dependencies]\nplanned = { version = \"0.1.0\", features = [\"unplanned\"] }\n",
        ),
    ),
    ("extending/build.rs", "fn main() {}\n"),
    ("extending/src/lib.rs", ""),
    (
        "doubling/Cargo.toml",
        concat!(
            "[package]\nname = \"doubling\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
            "[dependencies]\nplanned = \"0.1.0\"\n",
            "[build-dependencies]\nplanned = \"0.1.0\"\n",
        ),
    ),
    ("doubling/build.rs", "fn main() {}\n"),
    ("doubling/src/lib.rs", ""),
];
