# SPDX-License-Identifier: GPL-3.0-only
{ arguments }:
let
  input = builtins.fromJSON arguments;
  checkout = import ./checkout-sources.nix { inherit (input) nixpkgs root projections; };
  inherit (checkout) sources directory;
  types = import ./types.nix;
  byDirectory =
    value:
    builtins.listToAttrs (
      map (relative: {
        name = relative;
        value = value (directory relative);
      }) input.directories
    );
in
{
  needsEngine = byDirectory (
    packageDirectory: sources.layerRouteOf packageDirectory == types.layerRoutes.frameworkWithEngine
  );
  testedCrates = byDirectory (
    packageDirectory: sources.packageTests.testedCrates.${sources.packageName packageDirectory}
  );
  inherit (sources) nativeNames;
}
