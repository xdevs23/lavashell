# SPDX-License-Identifier: GPL-3.0-only
{ arguments }:
let
  input = builtins.fromJSON arguments;
  pkgs = import input.nixpkgs { };
  suppliedCargo = pkgs.cargo.overrideAttrs (old: {
    pname = old.pname + "-supplied";
  });
  rustPlatform = pkgs.makeRustPlatform {
    cargo = suppliedCargo;
    inherit (pkgs) rustc;
  };
in
{
  vendor =
    (import (/. + input.nix + "/cargo-vendor.nix") {
      inherit pkgs rustPlatform;
      inherit (input) commits;
    } (/. + input.lock)).drvPath;
  suppliedCargo = suppliedCargo.drvPath;
  packageSetCargo = pkgs.cargo.drvPath;
}
