# SPDX-License-Identifier: GPL-3.0-only
{
  lib,
  root,
  projections,
  toml,
  workspaceCrates,
  packageTests,
  lock,
  targets,
}:
let
  contract = import ./projection-contract.nix;
  types = import ./types.nix;
  inherit (workspaceCrates)
    workspace
    expandDependency
    relative
    memoizePerMember
    packageName
    crateNames
    localCrates
    nativeDirectory
    nativeNames
    buildScript
    externalDependencies
    dependencyKinds
    dependencyTables
    ;
  compileManifest =
    manifest:
    (lib.filterAttrs (
      name: _:
      builtins.elem name (
        dependencyKinds
        ++ [
          "features"
          "target"
          "lib"
          "bin"
          "test"
          "bench"
          "example"
        ]
      )
    ) manifest)
    // {
      package = lib.filterAttrs (
        name: _:
        builtins.elem name [
          "name"
          "version"
          "edition"
          "rust-version"
          "links"
          "build"
          "autobins"
          "autotests"
          "autoexamples"
          "autobenches"
        ]
      ) manifest.package;
    };
  projectCrates =
    package: crates: lockData:
    let
      members = map (crate: relative crate.key) crates;
      used = lib.unique (
        lib.concatMap (
          crate:
          lib.concatMap (
            table:
            lib.attrNames (
              lib.filterAttrs (
                _: dependency: builtins.isAttrs dependency && (dependency.workspace or false)
              ) table
            )
          ) (dependencyTables crate.manifest)
        ) crates
      );
      manifest = {
        workspace = workspace.workspace // {
          inherit members;
          dependencies = lib.getAttrs used workspace.workspace.dependencies;
          package = lib.getAttrs (lib.unique (
            lib.concatMap (
              crate:
              lib.attrNames (
                lib.filterAttrs (
                  _: value: builtins.isAttrs value && (value.workspace or false)
                ) crate.manifest.package
              )
            ) crates
          )) workspace.workspace.package;
        };
      }
      // lib.filterAttrs (
        name: _:
        builtins.elem name [
          "profile"
          "replace"
        ]
      ) workspace
      // lib.optionalAttrs (patch != { }) { inherit patch; };
      patch = import ./cargo-patch.nix { inherit lib; } (workspace.patch or { }) lockData;
      lockFile = builtins.toFile "Cargo.lock" (toml.lock lockData);
    in
    {
      inherit
        crates
        members
        manifest
        lockFile
        ;
      selectedPackages = [ package ] ++ lib.intersectLists contract.companions (crateNames crates);
    };
  metadataFor = memoizePerMember (
    directory:
    let
      file = projections + "/${packageName directory}.json";
    in
    if builtins.pathExists file then builtins.fromJSON (builtins.readFile file) else null
  );
  nativeMetadata = builtins.fromJSON (builtins.readFile (projections + "/native.json"));
  project = memoizePerMember (
    directory:
    let
      crates = localCrates directory;
      metadata = metadataFor directory;
      baseline = if metadata == null then nativeMetadata.lock else metadata.normalLock;
    in
    projectCrates (packageName directory) crates (lock.projected baseline (crateNames crates))
  );
  withoutNative =
    manifest:
    let
      prune =
        table:
        lib.filterAttrs (
          name: dependency:
          let
            expanded = expandDependency name dependency;
            package = if builtins.isAttrs expanded then expanded.package or name else name;
          in
          !(builtins.elem package nativeNames)
        ) table;
    in
    manifest
    // lib.genAttrs (lib.filter (kind: builtins.hasAttr kind manifest) dependencyKinds) (
      kind: prune manifest.${kind}
    )
    // lib.optionalAttrs (manifest ? target) {
      target = lib.mapAttrs (_: withoutNative) manifest.target;
    };
  engineCrates =
    directory:
    lib.filter (crate: !(builtins.elem crate.manifest.package.name nativeNames)) (
      localCrates directory
    );
  stubLibrary = {
    path = contract.stub.library;
    main = false;
  };
  stubPackage = name: script: {
    inherit name;
    inherit (contract.stub) version;
    inherit (workspace.workspace.package) edition;
    autobins = false;
    build = if script == null then false else script;
  };
  stubTargets =
    script:
    [ stubLibrary ]
    ++ lib.optional (script != null) {
      path = script;
      main = true;
    };
  engineStub =
    crate:
    let
      retained = withoutNative crate.manifest;
      script = buildScript crate;
    in
    crate
    // {
      stubTargets = stubTargets script;
      manifest =
        lib.filterAttrs (
          name: _:
          builtins.elem name (
            dependencyKinds
            ++ [
              "features"
              "target"
            ]
          )
        ) retained
        // {
          package = stubPackage retained.package.name script;
          lib = {
            path = contract.stub.library;
          }
          // lib.optionalAttrs (retained.lib.proc-macro or false) {
            proc-macro = true;
          };
        };
    };
  activationMembers =
    metadata: run:
    let
      name = contract.stub.activations.${run};
      activations = metadata.features.${run} or { };
      script = if activations ? build-dependencies then contract.stub.buildScript else null;
    in
    lib.optional (activations != { }) {
      key = "${toString root}/${name}";
      stubTargets = stubTargets script;
      manifest = activations // {
        package = stubPackage name script;
        lib = {
          path = contract.stub.library;
        };
      };
    };
  engineSeedProject =
    directory:
    let
      metadata = metadataFor directory;
      rootName = packageName directory;
      stubs = map engineStub (engineCrates directory);
      buildActivations = activationMembers metadata types.layerRuns.build;
      testActivations = activationMembers metadata types.layerRuns.test;
      crates = stubs ++ buildActivations ++ testActivations;
      projected = projectCrates rootName crates (
        lock.engine (
          metadata.engineLock
          // {
            package = map (
              package: package // lib.optionalAttrs (!(package ? source)) { inherit (contract.stub) version; }
            ) metadata.engineLock.package;
          }
        ) (crateNames crates)
      );
    in
    if metadata == null then
      throw "Run nix run .#refresh-cargo-projections for ${rootName}"
    else
      projected
      // {
        selectedPackages = projected.selectedPackages ++ crateNames buildActivations;
        testedByLayerAbove =
          lib.intersectLists (crateNames stubs) packageTests.testedCrates.${rootName}
          ++ crateNames testActivations;
      };
  plan = projectedWorkspace: {
    manifest = toml.manifest projectedWorkspace.manifest;
    lock = builtins.readFile projectedWorkspace.lockFile;
    crates = map (crate: {
      member = relative crate.key;
      manifest = toml.manifest (compileManifest crate.manifest);
      targets = targets crate;
    }) projectedWorkspace.crates;
  };
  buildsOnOwnRegistryLayer =
    directory:
    toString directory == toString nativeDirectory
    || layerRouteOf directory == types.layerRoutes.registryOnly;
  registrySeedProject =
    directory:
    project directory
    // {
      testedByLayerAbove =
        lib.optionals (buildsOnOwnRegistryLayer directory)
          packageTests.testedCrates.${packageName directory};
    };
  seedProject =
    directory: layer:
    let
      projected =
        if layer == types.layers.engine then engineSeedProject directory else registrySeedProject directory;
      seed = plan projected // {
        inherit (projected) testedByLayerAbove;
      };
    in
    projected
    // {
      inherit seed;
      seedHash = builtins.hashString "sha256" (builtins.toJSON seed);
    };
  seedPlan =
    directory: layer:
    let
      projected = seedProject directory layer;
    in
    projected.seed // { inherit (projected) seedHash selectedPackages; };
  nativeRegistry = map (package: package.name) (
    lib.filter (package: package ? source) nativeMetadata.lock.package
  );
  frameworkRoot =
    lib.throwIfNot (builtins.elem contract.frameworkRoot nativeNames)
      "frameworkRoot ${contract.frameworkRoot} in nix/projection-contract.json is not a crate that ${contract.nativeDirectory} depends on"
      contract.frameworkRoot;
  layerRoute =
    { package, crates }:
    let
      names = crateNames crates;
      needsEngine =
        lib.any (dependency: !(builtins.elem dependency nativeRegistry)) (externalDependencies crates)
        || lib.any (name: name != package && !(builtins.elem name nativeNames)) names;
    in
    if builtins.elem frameworkRoot names && needsEngine then
      types.layerRoutes.frameworkWithEngine
    else if builtins.elem (packageName nativeDirectory) names then
      types.layerRoutes.framework
    else
      types.layerRoutes.registryOnly;
  layerRouteOf =
    directory:
    layerRoute {
      package = packageName directory;
      crates = localCrates directory;
    };
in
{
  inherit
    compileManifest
    metadataFor
    nativeMetadata
    project
    plan
    seedProject
    seedPlan
    layerRouteOf
    ;
}
