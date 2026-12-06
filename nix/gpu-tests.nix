# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  rustPackageDefaults,
  crateRequirements,
  builds,
}:
let
  inherit (pkgs) lib;
  deferral = import ./gpu-test-deferral.nix { inherit pkgs; };
  gpuTestRunner = import ./gpu-test-runner.nix { inherit pkgs; };
  runtime = import ./runtime.nix { inherit pkgs; };
  suites = lib.concatMap (build: map (crate: { inherit crate build; }) build.gpuTestCrates) (
    lib.filter (build: build.gpuTestCrates != [ ]) builds
  );
  crates = map (suite: suite.crate) suites;
  suiteEnvironments = lib.genAttrs crates (
    crate: rustPackageDefaults.env // (crateRequirements.requirementOf crate).checkEnvironment
  );
  wrapperFlags =
    crate:
    let
      requirement = crateRequirements.requirementOf crate;
    in
    lib.concatLists (
      lib.mapAttrsToList (name: value: [
        "--set"
        name
        value
      ]) suiteEnvironments.${crate}
    )
    ++ [
      "--prefix"
      "PATH"
      ":"
      (lib.makeBinPath (rustPackageDefaults.nativeCheckInputs ++ requirement.nativeCheckInputs))
      "--prefix"
      "LD_LIBRARY_PATH"
      ":"
      (lib.makeLibraryPath runtime.libraries)
    ];
  wrappedSuites =
    pkgs.runCommand "lavashell-gpu-test-suites"
      {
        nativeBuildInputs = [
          pkgs.makeWrapper
          pkgs.patchelf
        ];
      }
      (
        ''
          shopt -s failglob
        ''
        + lib.concatMapStrings (suite: ''
          for test in ${suite.build}/${deferral.suites}/${suite.crate}/*; do
            copy="$out/${deferral.suites}/${suite.crate}/''${test##*/}"
            install -D -m 755 "$test" "$copy"
            patchelf --shrink-rpath "$copy"
            wrapProgram "$copy" \
              ${lib.escapeShellArgs (wrapperFlags suite.crate)}
          done
        '') suites
      );
  inherit (gpuTestRunner) name;
  runner = pkgs.writeShellApplication {
    inherit name;
    runtimeInputs = [ pkgs.coreutils ];
    text = gpuTestRunner.script {
      suites = "${wrappedSuites}/${deferral.suites}";
      inherit crates;
    };
  };
in
lib.throwIfNot (lib.allUnique crates) "a crate has its GPU tests deferred by more than one build" (
  pkgs.symlinkJoin {
    inherit name;
    paths = [
      runner
      wrappedSuites
    ];
    passthru = { inherit crates suiteEnvironments; };
    meta = {
      description = "Run the tests that need a GPU on the graphics card of this machine";
      license = lib.licenses.gpl3Only;
      platforms = [ "x86_64-linux" ];
      mainProgram = name;
    };
  }
)
