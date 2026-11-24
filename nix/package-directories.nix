# SPDX-License-Identifier: GPL-3.0-only
{ lib, root }:
let
  contract = import ./projection-contract.nix;
  runnable = lib.filterAttrs (
    name: type:
    type == "directory"
    && builtins.pathExists (root + "/examples/${name}/Cargo.toml")
    && builtins.pathExists (root + "/examples/${name}/src/main.rs")
  ) (builtins.readDir (root + "/examples"));
  relative = rec {
    examples = lib.mapAttrs (name: _: "examples/${name}") runnable;
    packaged = contract.packagedCrates;
    all = lib.attrsets.unionOfDisjoint examples packaged;
  };
  absolute = lib.mapAttrs (_: lib.mapAttrs (_: directory: root + "/${directory}")) relative;
in
{
  inherit relative;
  inherit (absolute) examples packaged all;
}
