# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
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
  ];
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
      ]) portableCrates
    )
    // {
      pname = "lavashell-web-clippy-${target}";
      inherit (sources) version;
      inherit (sources.sourceAndCargoDeps sources.nativeDirectory) src cargoDeps;
      inherit (artifactRecord) nativeBuildInputs;
      env = assets.environment;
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
    // {
      packages = [
        rust
        pkgs.nixfmt
      ];
    }
  );
}
