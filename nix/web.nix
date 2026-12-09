# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  root,
  toolchain,
  sources,
  assets,
}:
let
  inherit (toolchain) rust rustPlatform target;
  inherit (pkgs) lib;
  artifactRecord = import ./cargo-artifact-record.nix { inherit pkgs; };
  portableCrates = [
    "lavashell-ids"
    "lavashell-actor"
    "lavashell-enum-values"
    "lavashell-error-chain"
    "lavashell-effect-quality"
    "lavashell-thread-cpu-clock"
    "lavashell-store"
    "lavashell-core"
    "lavashell-draw"
    "lavashell-draw-shaders"
    "lavashell-draw-gpu"
    "lavashell-draw-fonts"
    "lavashell-draw-text"
    "lavashell-draw-image"
    "lavashell-draw-glass"
    "lavashell-renderer"
    "lavashell-platform"
    "lavashell-materials"
    "lavashell-components"
    "lavashell-lucide"
    "lavashell-keyboard"
    "lavashell-runtime"
    "lavashell-web-host"
  ];
  webCrates = [
    "lavashell-webgpu"
    "lavashell-draw-webgpu"
    "lavashell-web"
    "lavashell-renderer-webgpu"
    "lavashell"
    "lavashell-web-counter"
  ];
  wasmBindgenVersion =
    (lib.findFirst (
      package: package.name == "wasm-bindgen"
    ) (throw "wasm-bindgen missing from Cargo.lock") (lib.importTOML (root + "/Cargo.lock")).package)
    .version;
  wasmBindgenCli = pkgs.buildWasmBindgenCli rec {
    src = pkgs.fetchCrate {
      pname = "wasm-bindgen-cli";
      version = wasmBindgenVersion;
      hash = "sha256-pcecKQd7E8Opw6bkFoE569epUi7gh5qpQF1e5PJY6V8=";
    };
    cargoDeps = pkgs.rustPlatform.fetchCargoVendor {
      inherit src;
      inherit (src) pname version;
      hash = "sha256-vmUrWVU7kPJJxO5qIVeAkwQyWDELO1Z4Z5gitz2kco8=";
    };
  };
  cargoTargetVariable = lib.toUpper (lib.replaceStrings [ "-" ] [ "_" ] target);
  targetEnvironment."CARGO_TARGET_${cargoTargetVariable}_RUSTFLAGS" = "--cfg=web_sys_unstable_apis";
  lintPackages = import ./cargo-clippy.nix {
    inherit pkgs;
    rustcTarget = target;
    cargoTargets = "--lib";
  };
  clippy = rustPlatform.buildRustPackage (
    lintPackages (
      lib.concatMap (crate: [
        "--package"
        crate
      ]) (portableCrates ++ webCrates)
    )
    // {
      pname = "lavashell-web-clippy-${target}";
      inherit (sources) version;
      src = root;
      inherit (sources.cargoWorkspaces.main) cargoDeps;
      inherit (artifactRecord) nativeBuildInputs;
      env = assets.environment // targetEnvironment;
      dontBuild = true;
      doCheck = false;
      dontFixup = true;
      installPhase = ''
        touch "$out"
      '';
      meta.license = lib.licenses.gpl3Only;
    }
  );
  webCounterCanvasId = "lavashell";
  webCounterWasmName = "lavashell_web_counter";
  webCounterHtml = ''
    <!doctype html>
    <html lang="en">
      <head>
        <meta charset="utf-8" />
        <meta name="viewport" content="width=device-width, initial-scale=1" />
        <title>Lavashell</title>
        <style>
          html, body { margin: 0; width: 100%; height: 100%; overflow: hidden; }
          #${webCounterCanvasId} { display: block; width: 100%; height: 100%; }
        </style>
      </head>
      <body>
        <canvas id="${webCounterCanvasId}"></canvas>
        <script type="module">
          import init from "./${webCounterWasmName}.js";
          init();
        </script>
      </body>
    </html>
  '';
  webCounter = rustPlatform.buildRustPackage {
    pname = "lavashell-web-counter";
    inherit (sources) version;
    src = root;
    inherit (sources.cargoWorkspaces.main) cargoDeps;
    nativeBuildInputs = [ wasmBindgenCli ];
    env =
      assets.environment
      // targetEnvironment
      // {
        LAVASHELL_WEB_CANVAS_ID = webCounterCanvasId;
      };
    buildPhase = ''
      runHook preBuild
      cargo build --frozen --target ${target} --profile packaged --package lavashell-web-counter --lib
      runHook postBuild
    '';
    doCheck = false;
    installPhase = ''
      runHook preInstall
      mkdir -p "$out"
      wasm-bindgen --target web --out-dir "$out" "target/${target}/packaged/${webCounterWasmName}.wasm"
      printf '%s' ${lib.escapeShellArg webCounterHtml} > "$out/index.html"
      runHook postInstall
    '';
    meta.license = lib.licenses.gpl3Only;
  };
in
{
  packages."web-counter" = webCounter;
  checks = {
    "web-clippy-${target}" = clippy;
    "web-counter" = webCounter;
  };
  shell = pkgs.mkShell (
    assets.environment
    // targetEnvironment
    // {
      packages = [
        rust
        wasmBindgenCli
        pkgs.nixfmt
      ];
    }
  );
}
