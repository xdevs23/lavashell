# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  rustPlatform,
  root,
  cargoWorkspace,
}:
let
  cargoWorkspaces = pkgs.lib.importTOML ./cargo-workspaces.toml;
  workspace = cargoWorkspace.directory;
  directory = root + "/${workspace}";
  manifest = pkgs.lib.importTOML (directory + "/Cargo.toml");
  pathDependencies = map (dependency: directory + "/${dependency.path}") (
    builtins.filter (dependency: dependency ? path) (
      builtins.attrValues manifest.workspace.dependencies
    )
  );
  defaultMembersSource = import ./default-members-source.nix {
    inherit (pkgs) lib;
    workspaceCrates = import ./workspace-crates.nix {
      inherit (pkgs) lib;
      inherit root;
    };
  } { inherit root workspace pathDependencies; };
  inheritedRootManifest = (pkgs.formats.toml { }).generate "Cargo.toml" {
    workspace =
      pkgs.lib.getAttrs cargoWorkspaces.inherited-tables
        (pkgs.lib.importTOML (root + "/Cargo.toml")).workspace;
  };
  testPackage = "lavashell-nix-tests";
  inherit
    (import ./cargo-workspace-packages.nix {
      inherit
        pkgs
        rustPlatform
        root
        cargoWorkspace
        ;
    })
    package
    check
    ;
in
{
  tools = package {
    pname = "lavashell-build-layers";
    inherit (defaultMembersSource) src;
    postPatch = ''
      cp ${inheritedRootManifest} Cargo.toml
      ${defaultMembersSource.writeUnbuiltStubs}
    '';
    cargoRoot = workspace;
    buildAndTestSubdir = workspace;
  };
  nixTests = check {
    pname = testPackage;
    src = root;
    cargoBuildFlags = [
      "--package"
      testPackage
    ];
    cargoTestFlags = [
      "--package"
      testPackage
    ];
    nativeCheckInputs = [ pkgs.nix ];
    env.LAVASHELL_NIXPKGS = "${pkgs.path}";
    preCheck = ''
      export HOME="$TMPDIR" NIX_STORE_DIR="$TMPDIR/store" NIX_STATE_DIR="$TMPDIR/state" NIX_LOG_DIR="$TMPDIR/log"
      nix-store --init
    '';
  };
}
