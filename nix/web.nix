# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  root,
  toolchain,
  sources,
  assets,
}:
let
  inherit (toolchain) rust rustPlatform target;
  inherit (pkgs) lib;
  artifactRecord = import ./cargo-artifact-record.nix { inherit pkgs; };
  portableCrates = [
    "lavashell-ids"
    "lavashell-actor"
    "lavashell-enum-values"
    "lavashell-error-chain"
    "lavashell-effect-quality"
    "lavashell-thread-cpu-clock"
    "lavashell-store"
    "lavashell-core"
    "lavashell-draw"
    "lavashell-draw-shaders"
    "lavashell-draw-gpu"
    "lavashell-draw-fonts"
    "lavashell-draw-text"
    "lavashell-draw-image"
    "lavashell-draw-glass"
    "lavashell-renderer"
    "lavashell-platform"
    "lavashell-materials"
    "lavashell-components"
    "lavashell-lucide"
    "lavashell-keyboard"
    "lavashell-runtime"
    "lavashell-web-host"
  ];
  webCrates = [
    "lavashell-webgpu"
    "lavashell-draw-webgpu"
    "lavashell-web"
  ];
  cargoTargetVariable = lib.toUpper (lib.replaceStrings [ "-" ] [ "_" ] target);
  targetEnvironment."CARGO_TARGET_${cargoTargetVariable}_RUSTFLAGS" = "--cfg=web_sys_unstable_apis";
  lintPackages = import ./cargo-clippy.nix {
    inherit pkgs;
    rustcTarget = target;
    cargoTargets = "--lib";
  };
  clippy = rustPlatform.buildRustPackage (
    lintPackages (
      lib.concatMap (crate: [
        "--package"
        crate
      ]) (portableCrates ++ webCrates)
    )
    // {
      pname = "lavashell-web-clippy-${target}";
      inherit (sources) version;
      src = root;
      inherit (sources.cargoWorkspaces.main) cargoDeps;
      inherit (artifactRecord) nativeBuildInputs;
      env = assets.environment // targetEnvironment;
      dontBuild = true;
      doCheck = false;
      dontFixup = true;
      installPhase = ''
        touch "$out"
      '';
      meta.license = lib.licenses.gpl3Only;
    }
  );
in
{
  checks."web-clippy-${target}" = clippy;
  shell = pkgs.mkShell (
    assets.environment
    // targetEnvironment
    // {
      packages = [
        rust
        pkgs.nixfmt
      ];
    }
  );
}
