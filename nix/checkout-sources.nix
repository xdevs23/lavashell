# SPDX-License-Identifier: GPL-3.0-only
{
  nixpkgs,
  root,
  projections,
}:
let
  checkout = /. + root;
  inherit
    (import ./workspace-projection.nix {
      lib = import (nixpkgs + "/lib");
      root = checkout;
      projections = /. + projections;
    })
    workspaceCrates
    packageTests
    projection
    ;
in
{
  sources = {
    inherit (projection) layerRouteOf seedPlan;
    inherit (workspaceCrates) packageName nativeNames;
    inherit packageTests;
  };
  directory = relative: checkout + "/${relative}";
}
