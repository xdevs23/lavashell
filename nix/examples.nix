# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  root,
  rustPlatform,
  sources,
  assets,
}:
let
  inherit (pkgs) lib;
  contract = import ./projection-contract.nix;
  types = import ./types.nix;
  inherit (sources) packageDirectories;
  inherit (sources.packageTests) closures testedCrates;
  launches = {
    wayland-input = {
      kind = types.launchKinds.helper;
      arguments = [ "--keyboard" ];
    };
  };
  notices = import ./notices.nix {
    inherit
      pkgs
      sources
      root
      rustPlatform
      ;
  };
  rustPackageDefaults = import ./rust-package.nix {
    inherit pkgs assets;
    inherit (sources) version;
  };
  crateRequirements = import ./crate-requirements.nix { inherit pkgs assets; };
  layerTools = import ./build-layers.nix {
    inherit pkgs root rustPlatform;
    cargoWorkspace = sources.cargoWorkspaces.buildLayers;
  };
  buildLayers = layerTools.tools;
  artifactLayers = import ./artifact-layers.nix { inherit lib; };
  checkStubLayerReuse = import ./stub-layer-reuse-check.nix { inherit pkgs buildLayers; };
  artifacts = import ./artifacts.nix {
    inherit
      pkgs
      rustPlatform
      sources
      rustPackageDefaults
      buildLayers
      crateRequirements
      ;
  };
  inherit (sources) nativeDirectory;
  registry = artifacts.registry nativeDirectory;
  framework = artifacts.framework nativeDirectory [ registry ] {
    example = false;
    tested = testedCrates.${sources.packageName nativeDirectory};
  };
  buildPackage =
    name: directory:
    let
      program = sources.packageName directory;
      library = !builtins.pathExists (directory + "/src/main.rs");
      closure = closures.${program};
      tested = testedCrates.${program};
      dependencies = lib.remove program closure;
      route = sources.layerRouteOf directory;
      withEngine = route == types.layerRoutes.frameworkWithEngine;
      engine = if withEngine then artifacts.engine directory else null;
      unified =
        if withEngine then artifacts.unified directory { inherit registry engine; } tested else null;
      requirements = crateRequirements.requirementsOf dependencies;
      routed =
        {
          ${types.layerRoutes.registryOnly} = artifacts.registry directory;
          ${types.layerRoutes.framework} = framework;
          ${types.layerRoutes.frameworkWithEngine} = artifacts.framework directory [ framework unified ] {
            inherit tested;
          };
        }
        .${route};
      withLibraryLayer = builtins.elem name contract.libraryLayers;
      featuresEnabledByDependents = lib.optionals withLibraryLayer (
        sources.dependencyFeaturesEnabledByDependents {
          inherit directory;
          dependents = lib.filter (
            other: other != directory && builtins.elem program (sources.packageNames other)
          ) (lib.attrValues packageDirectories.all);
        }
      );
      local =
        if withLibraryLayer then
          artifacts.framework directory [ routed ] {
            example = false;
            features = featuresEnabledByDependents;
            tested = lib.remove program tested;
          }
        else
          routed;
      libraries = map (library: library.frameworkArtifacts) (
        lib.filter (
          library: builtins.elem (sources.packageName library.directory) dependencies
        ) libraryCrates
      );
      restoredLayers = [ local ] ++ libraries;
      stubLayerReuseChecks = [
        (checkStubLayerReuse {
          checkedBuild = types.checkedBuilds.consumer;
          lowerLayers = restoredLayers;
        })
      ];
      inherit (sources.project directory) selectedPackages;
      sourceAndCargoDeps = sources.sourceAndCargoDeps directory;
      testPackages = lib.subtractLists (artifacts.packagesTestedThrough [
        framework
        local
      ]) tested;
    in
    rustPlatform.buildRustPackage (
      rustPackageDefaults
      // artifacts.tests testPackages
      // artifacts.lint testPackages
      // artifacts.enableFeatures featuresEnabledByDependents
      // import ./vendored-source.nix sourceAndCargoDeps
      // crateRequirements.checkConfigurationOf rustPackageDefaults testPackages
      // {
        pname = "lavashell-${name}";
        cargoBuildFlags =
          artifacts.flags selectedPackages
          ++ [ "--frozen" ]
          ++ lib.optionals (!library) [
            "--bin"
            program
          ]
          ++ rustPackageDefaults.cargoBuildFlags;
        postInstall =
          rustPackageDefaults.postInstall
          + ''
            install -Dm444 ${notices { inherit directory; }} "$out/share/licenses/lavashell/rust-crates.txt"
          ''
          + lib.concatMapStrings (requirement: requirement.installLicenses) requirements
          + lib.concatMapStrings (check: check.script) stubLayerReuseChecks;
        preBuild = artifactLayers.restore restoredLayers;
        passthru = {
          inherit
            directory
            route
            stubLayerReuseChecks
            testPackages
            ;
          source = sourceAndCargoDeps.src;
          gpuTestCrates = crateRequirements.testedOnGpu testPackages;
          registryArtifacts = registry;
          engineArtifacts = engine;
          unifiedArtifacts = unified;
          frameworkArtifacts = local;
          libraryArtifacts = libraries;
        };
        meta = rustPackageDefaults.meta // lib.optionalAttrs (!library) { mainProgram = program; };
      }
    );
  packagesByName = lib.mapAttrs buildPackage packageDirectories.all;
  packagedCrates = lib.getAttrs (lib.attrNames packageDirectories.packaged) packagesByName;
  libraryCrates = lib.attrValues (lib.getAttrs contract.libraryLayers packagedCrates);
  packages = lib.getAttrs (lib.attrNames packageDirectories.examples) packagesByName // {
    inherit (packagedCrates) wayland-input;
  };
  examples = pkgs.symlinkJoin {
    name = "lavashell-examples-${sources.version}";
    paths = lib.attrValues packages;
    passthru.packages = lib.attrValues packages;
    meta = rustPackageDefaults.meta;
  };
  gpu-tests = import ./gpu-tests.nix {
    inherit pkgs rustPackageDefaults crateRequirements;
    builds = lib.unique (
      lib.concatMap (package: [ package ] ++ artifactLayers.stack [ package.frameworkArtifacts ]) (
        lib.attrValues packagesByName
      )
    );
  };
in
{
  reference = packagedCrates.bevy;
  inherit buildLayers packagedCrates;
  packages = packages // {
    inherit examples;
  };
  gpuTests = {
    package = gpu-tests;
    app = {
      type = "app";
      program = lib.getExe gpu-tests;
      meta.description = gpu-tests.meta.description;
      meta.lavashellHost = types.hosts.gpu;
    };
  };
  apps = lib.mapAttrs (name: value: {
    type = "app";
    program = lib.getExe value;
    meta.description = value.meta.description;
    meta.lavashellHost = types.hosts.wayland;
    meta.lavashellLaunch =
      launches.${name} or {
        kind = types.launchKinds.window;
        arguments = [ ];
      };
  }) packages;
  checks =
    let
      crateCargoCheck = import ./crate-cargo-check.nix {
        inherit
          pkgs
          rustPlatform
          root
          sources
          rustPackageDefaults
          ;
      };
    in
    packagedCrates
    // {
      inherit
        registry
        framework
        examples
        gpu-tests
        ;
      nix-tests = layerTools.nixTests;
      desktop-removal = crateCargoCheck {
        pname = "lavashell-desktop-removal";
        crate = "lavashell";
        subcommand = "clippy";
        arguments = [
          "--no-default-features"
          "--"
          "--deny"
          "warnings"
        ];
      };
      source-limits =
        pkgs.runCommand "lavashell-source-limits"
          {
            nativeBuildInputs = [
              rustPlatform.rust.cargo
              packagedCrates.source-rules
            ];
          }
          ''
            cd ${root}
            lavashell-source-rules
            touch "$out"
          '';
    };
}
