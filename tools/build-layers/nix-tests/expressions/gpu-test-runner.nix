# SPDX-License-Identifier: GPL-3.0-only
{ arguments }:
let
  input = builtins.fromJSON arguments;
  gpuTestRunner = import (/. + input.nix + "/gpu-test-runner.nix") {
    pkgs = import input.nixpkgs { };
  };
in
{
  script = gpuTestRunner.script { inherit (input) suites crates; };
}
