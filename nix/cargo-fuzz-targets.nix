# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  rustPlatform,
  root,
  cargoWorkspace,
}:
let
  inherit (pkgs) lib;
  workspace = cargoWorkspace.directory;
  directory = root + "/${workspace}";
  manifest = lib.importTOML (directory + "/Cargo.toml");
  memberDirectories = map (member: directory + "/${member}") manifest.workspace.members;
  pathDependencies = map (dependency: directory + "/${dependency.path}") (
    builtins.filter (dependency: dependency ? path) (
      builtins.attrValues manifest.workspace.dependencies
    )
  );
  workspaceCrates = import ./workspace-crates.nix { inherit lib root; };
  fuzzedCrateDirectories = map (crate: /. + crate.key) (
    lib.concatMap workspaceCrates.localCrates (lib.subtractLists memberDirectories pathDependencies)
  );
  inherit
    (import ./cargo-workspace-packages.nix {
      inherit
        pkgs
        rustPlatform
        root
        cargoWorkspace
        ;
    })
    check
    ;
in
check {
  pname = "${baseNameOf (dirOf workspace)}-fuzz";
  src = lib.fileset.toSource {
    inherit root;
    fileset = lib.fileset.unions (
      [
        (root + "/Cargo.toml")
        (root + "/clippy.toml")
        directory
      ]
      ++ fuzzedCrateDirectories
    );
  };
  nativeBuildInputs = [ pkgs.cargo-fuzz ];
  buildPhase = ''
    runHook preBuild
    pushd ${workspace}
    ${lib.concatMapStrings (member: ''
      cargo fuzz build --fuzz-dir ${member} --sanitizer none --debug-assertions
    '') manifest.workspace.members}
    popd
    runHook postBuild
  '';
  doCheck = false;
}
