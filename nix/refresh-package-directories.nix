# SPDX-License-Identifier: GPL-3.0-only
{ arguments }:
let
  input = builtins.fromJSON arguments;
  lib = import "${input.nixpkgs}/lib";
  inherit
    (import ./package-directories.nix {
      inherit lib;
      root = /. + input.root;
    })
    relative
    ;
in
lib.attrValues relative.all
