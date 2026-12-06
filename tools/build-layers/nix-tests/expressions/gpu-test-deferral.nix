# SPDX-License-Identifier: GPL-3.0-only
{ arguments }:
let
  input = builtins.fromJSON arguments;
  deferral = import (/. + input.nix + "/gpu-test-deferral.nix") { pkgs = import input.nixpkgs { }; };
in
{
  inherit (deferral) suites;
  script = deferral.script [ input.deferredCrate ];
}
