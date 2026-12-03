# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  root,
  cargoWorkspace,
}:
let
  inherit (pkgs) lib;
  cargoWorkspaces = lib.importTOML ./cargo-workspaces.toml;
  cargoManifest = import ./cargo-manifest.nix { inherit lib; };
  workspace = cargoWorkspace.directory;
  directory = root + "/${workspace}";
  manifest = lib.importTOML (directory + "/Cargo.toml");
  rootWorkspace = (lib.importTOML (root + "/Cargo.toml")).workspace;
  pathsOf =
    base: dependencies:
    map (dependency: base + "/${dependency.path}") (
      builtins.filter (dependency: builtins.isAttrs dependency && dependency ? path) (
        builtins.attrValues dependencies
      )
    );
  inheritedNames =
    crateDirectory:
    lib.concatMap (
      table: lib.attrNames (lib.filterAttrs (_: dependency: dependency.workspace or false) table)
    ) (cargoManifest.dependencyTables (lib.importTOML (crateDirectory + "/Cargo.toml")));
  memberDirectories = map (member: directory + "/${member}") manifest.workspace.members;
  crateAt = path: {
    key = toString path;
    inherit path;
  };
  pathDependencyClosure = lib.genericClosure {
    startSet = map crateAt (
      builtins.filter (path: !builtins.elem path memberDirectories) (
        pathsOf directory manifest.workspace.dependencies
      )
    );
    operator =
      crate:
      map crateAt (pathsOf root (lib.getAttrs (inheritedNames crate.path) rootWorkspace.dependencies));
  };
  pathDependencies = map (crate: crate.path) pathDependencyClosure;
  defaultMembersSource = import ./default-members-source.nix {
    inherit lib;
    workspaceCrates = import ./workspace-crates.nix { inherit lib root; };
  } { inherit root workspace pathDependencies; };
  inheritedRootManifest = (pkgs.formats.toml { }).generate "Cargo.toml" {
    workspace = lib.getAttrs cargoWorkspaces.inherited-tables rootWorkspace // {
      dependencies = lib.getAttrs (lib.unique (
        lib.concatMap (crate: inheritedNames crate.path) pathDependencyClosure
      )) rootWorkspace.dependencies;
    };
  };
in
{
  inherit (defaultMembersSource) src;
  postPatch = ''
    cp ${inheritedRootManifest} Cargo.toml
    ${defaultMembersSource.writeUnbuiltStubs}
  '';
  cargoRoot = workspace;
  buildAndTestSubdir = workspace;
}
