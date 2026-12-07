# SPDX-License-Identifier: GPL-3.0-only
{ arguments }:
let
  input = builtins.fromJSON arguments;
  inherit (builtins) currentSystem;
  packageSets = {
    shared = import (/. + input.nix + "/package-set.nix") {
      inherit (input) nixpkgs;
      system = currentSystem;
    };
    everyLicenseAccepted = import input.nixpkgs {
      system = currentSystem;
      config.allowUnfree = true;
    };
  };
  pkgs = packageSets.${input.packageSet};
  inherit (pkgs) lib;
  unfreePackages = {
    unfree-fixture = pkgs.stdenvNoCC.mkDerivation {
      name = "unfree-fixture";
      meta.license = lib.licenses.unfree;
    };
    unfree-fixture-with-sdk-homepage-and-team = pkgs.stdenvNoCC.mkDerivation {
      name = "unfree-fixture-with-sdk-homepage-and-team";
      meta = {
        inherit (pkgs.androidenv.meta) homepage teams license;
      };
    };
  };
in
lib.mapAttrs (_: package: (builtins.tryEval package.drvPath).success) unfreePackages
