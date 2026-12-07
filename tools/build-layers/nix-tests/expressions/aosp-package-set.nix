# SPDX-License-Identifier: GPL-3.0-only
{ arguments }:
let
  input = builtins.fromJSON arguments;
  inherit (builtins) currentSystem;
  root = /. + input.root;
  packageSets = {
    shared = import (/. + input.nix + "/package-set.nix") {
      inherit (input) nixpkgs;
      system = currentSystem;
    };
    withoutApproval = import input.nixpkgs { system = currentSystem; };
  };
  pkgs = packageSets.${input.packageSet};
  inherit (pkgs) lib;
  sourcesAndAssets = import (/. + input.nix + "/sources-and-assets.nix") { inherit pkgs root; };
  inherit (pkgs) rustPlatform;
  examples =
    (import (/. + input.nix + "/examples-tree.nix") (
      sourcesAndAssets // { inherit pkgs root rustPlatform; }
    )).examples;
  toolchain = import (/. + input.nix + "/aosp-toolchain.nix") {
    inherit pkgs root;
    rustToolchain = _: {
      rust = pkgs.rustc;
      inherit rustPlatform;
    };
  };
  aosp = import (/. + input.nix + "/aosp.nix") {
    inherit pkgs toolchain root;
    inherit (sourcesAndAssets) sources assets;
    inherit (examples) buildLayers;
    aospRoundTrip = examples.packagedCrates.aosp-round-trip;
  };
  outputs =
    lib.mapAttrs (_: derivation: derivation.drvPath) (aosp.packages // aosp.checks)
    // lib.mapAttrs (_: app: app.program) aosp.apps
    // {
      shell = aosp.shell.drvPath;
    };
in
lib.mapAttrs (_: output: (builtins.tryEval output).success) outputs
