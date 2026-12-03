# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  root,
  rustToolchain,
  rustPlatform,
  cargoWorkspace,
  sources,
  assets,
  crossBuild,
}:
let
  inherit (pkgs) lib;
  toolPlatform =
    (rustToolchain {
      targets = [ ];
      extensions = [ "rustc-dev" ];
    }).rustPlatform;
  workspacePackage =
    workspace: workspacePlatform:
    (import ./cargo-workspace-packages.nix {
      inherit pkgs root;
      cargoWorkspace = workspace;
      rustPlatform = workspacePlatform;
    }).package;
  nestedWorkspace =
    workspace:
    import ./nested-cargo-workspace.nix {
      inherit pkgs root;
      cargoWorkspace = workspace;
    };
  # https://rustc-dev-guide.rust-lang.org/rustc-driver/intro.html
  driverEnvironment.RUSTC_BOOTSTRAP = "1";
  tool = workspacePackage cargoWorkspace toolPlatform (
    nestedWorkspace cargoWorkspace
    // {
      pname = "lavashell-reachability";
      env = driverEnvironment;
      meta = {
        license = lib.licenses.gpl3Only;
        mainProgram = "lavashell-reachability";
      };
    }
  );
  collect = arguments: ''
    lavashell-reachability collect --facts "$out" ${lib.escapeShellArgs arguments}
  '';
  factsBuild = {
    auditable = false;
    doCheck = false;
    dontInstall = true;
    dontFixup = true;
  };
  rustPackageDefaults = import ./rust-package.nix {
    inherit pkgs assets;
    inherit (sources) version;
  };
  hostFacts =
    attributes:
    rustPlatform.buildRustPackage (
      rustPackageDefaults
      // factsBuild
      // {
        src = root;
        inherit (sources.cargoWorkspaces.main) cargoDeps;
        nativeBuildInputs = rustPackageDefaults.nativeBuildInputs ++ [ tool ];
      }
      // attributes
    );
  linuxFacts = hostFacts {
    pname = "lavashell-reachability-facts";
    buildPhase = collect [ ];
  };
  withoutDesktopFacts = hostFacts {
    pname = "lavashell-reachability-facts-without-desktop";
    buildPhase = collect [
      "--no-default-features"
      "--package"
      "lavashell"
    ];
  };
  nestedFacts =
    {
      name,
      workspacePlatform,
      env ? { },
    }:
    let
      workspace = sources.cargoWorkspaces.${name};
      sourceRoot = lib.concatMapStringsSep "/" (_segment: "..") (lib.splitString "/" workspace.directory);
    in
    workspacePackage workspace workspacePlatform (
      nestedWorkspace workspace
      // factsBuild
      // {
        pname = "lavashell-reachability-facts-${name}";
        inherit env;
        nativeBuildInputs = [ tool ];
        buildPhase = ''
          cd "$cargoRoot"
        ''
        + collect [
          "--source-root"
          sourceRoot
        ];
      }
    );
  aospFacts = map (
    target:
    crossBuild (
      factsBuild
      // {
        pname = "lavashell-reachability-facts-${target}";
        inherit target;
        nativeBuildInputs = [ tool ];
        buildPhase = collect [
          "--target"
          target
          "--package"
          "lavashell"
          "--package"
          "lavashell-aosp"
        ];
      }
    )
  ) (lib.attrNames (import ./aosp-targets.nix));
in
{
  inherit tool;
  gate =
    pkgs.runCommand "lavashell-reachability-gate"
      {
        nativeBuildInputs = [ tool ];
      }
      ''
        lavashell-reachability report ${
          lib.escapeShellArgs (
            [
              linuxFacts
              withoutDesktopFacts
              (nestedFacts {
                name = "buildLayers";
                workspacePlatform = rustPlatform;
              })
              (nestedFacts {
                name = "reachability";
                workspacePlatform = toolPlatform;
                env = driverEnvironment;
              })
            ]
            ++ aospFacts
          )
        }
        touch "$out"
      '';
}
