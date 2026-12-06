# SPDX-License-Identifier: GPL-3.0-only
{ arguments }:
let
  input = builtins.fromJSON arguments;
  pkgs = import input.nixpkgs { };
  inherit (pkgs) lib;
  root = /. + input.root;
  sourcesAndAssets = import (/. + input.nix + "/sources-and-assets.nix") { inherit pkgs root; };
  inherit (sourcesAndAssets) assets;
  tree =
    (import (/. + input.nix + "/examples-tree.nix") (
      sourcesAndAssets
      // {
        inherit pkgs root;
        inherit (pkgs) rustPlatform;
      }
    )).examples;
  devShells = import (/. + input.nix + "/dev-shells.nix") {
    inherit pkgs assets;
    rust = pkgs.rustc;
  };
  workspaceCrates = import (/. + input.nix + "/workspace-crates.nix") { inherit lib root; };
  crateRequirements = import (/. + input.nix + "/crate-requirements.nix") { inherit pkgs assets; };
  artifactLayers = import (/. + input.nix + "/artifact-layers.nix") { inherit lib; };
  types = import (/. + input.nix + "/types.nix");
  members = map (
    member: workspaceCrates.packageName (root + "/${member}")
  ) workspaceCrates.workspace.workspace.members;
  withLayers =
    built:
    [ built ]
    ++ lib.optionals (built ? frameworkArtifacts) (artifactLayers.stack [ built.frameworkArtifacts ]);
  builds = lib.unique (
    lib.concatMap (check: lib.concatMap withLayers ([ check ] ++ check.packages or [ ])) (
      lib.attrValues tree.checks
    )
  );
  stringAttributes = lib.filterAttrs (_: builtins.isString);
in
{
  gpuCrates = crateRequirements.testedOnGpu members;
  inherit (assets) testEnvironment validationEnvironment;
  checks = map (built: {
    inherit (built)
      drvPath
      doCheck
      cargoTestFlags
      ;
    environment = stringAttributes built.drvAttrs;
    gpuTestCrates = built.gpuTestCrates or [ ];
  }) (lib.filter (built: built ? cargoTestFlags) builds);
  devShellEnvironments = lib.mapAttrs (_: shell: stringAttributes shell.drvAttrs) devShells;
  packagedGpuCrates = tree.gpuTests.package.crates;
  inherit (tree.gpuTests.package) suiteEnvironments;
  gpuTestsHost = tree.gpuTests.app.meta.lavashellHost;
  gpuHost = types.hosts.gpu;
}
