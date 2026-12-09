# SPDX-License-Identifier: GPL-3.0-only
{
  description = "Lavashell native Vulkan and Wayland UI toolkit";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  inputs.rust-overlay = {
    url = "github:oxalica/rust-overlay/e60029353d0c48d216bc4b065168ccd4079c166f";
    inputs.nixpkgs.follows = "nixpkgs";
  };
  inputs.advisory-db = {
    url = "github:rustsec/advisory-db";
    flake = false;
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
      advisory-db,
    }:
    let
      system = "x86_64-linux";
      root = ./.;
      pkgs = import ./nix/package-set.nix { inherit nixpkgs system; };
      inherit (pkgs) lib;
      types = import ./nix/types.nix;
      rustToolchain = import ./nix/rust-toolchain.nix { inherit pkgs rust-overlay; };
      inherit (rustToolchain { targets = [ ]; }) rust rustPlatform;
      toolchain = import ./nix/aosp-toolchain.nix {
        inherit
          pkgs
          rustToolchain
          root
          ;
      };
      webToolchain = import ./nix/web-toolchain.nix { inherit rustToolchain; };
      inherit (import ./nix/sources-and-assets.nix { inherit pkgs rustPlatform root; }) sources assets;
      inherit
        (import ./nix/examples-tree.nix {
          inherit
            pkgs
            root
            rustPlatform
            sources
            assets
            ;
        })
        examples
        ;
      projectionRefresh = import ./nix/projection-refresh.nix {
        inherit pkgs rustPlatform;
        inherit (examples) buildLayers;
      };
      aosp = import ./nix/aosp.nix {
        inherit
          pkgs
          toolchain
          root
          sources
          assets
          ;
        inherit (examples) buildLayers;
        aospRoundTrip = examples.packagedCrates.aosp-round-trip;
      };
      web = import ./nix/web.nix {
        inherit
          pkgs
          root
          sources
          assets
          ;
        toolchain = webToolchain;
      };
      reachability = import ./nix/reachability.nix {
        inherit
          pkgs
          root
          rustToolchain
          rustPlatform
          sources
          assets
          ;
        inherit (aosp) crossBuild;
        cargoWorkspace = sources.cargoWorkspaces.reachability;
      };
      dependencies = import ./nix/dependency-check.nix {
        inherit
          pkgs
          root
          rustPlatform
          ;
        inherit (sources) cargoWorkspaces;
        advisoryDatabase = advisory-db;
      };
    in
    {
      packages.${system} =
        examples.packages
        // aosp.packages
        // web.packages
        // {
          default = examples.packages.counter;
          gpu-tests = examples.gpuTests.package;
          lucide-static = assets.lucide;
          reachability = reachability.tool;
        };
      apps.${system} =
        examples.apps
        // aosp.apps
        // {
          default = examples.apps.counter;
          gpu-tests = examples.gpuTests.app;
          yanked-crates = {
            type = "app";
            program = lib.getExe dependencies.yankedCrates;
            meta.description = dependencies.yankedCrates.meta.description;
            meta.lavashellHost = types.hosts.checkout;
          };
          refresh-cargo-projections = {
            type = "app";
            program = lib.getExe projectionRefresh;
            meta.description = projectionRefresh.meta.description;
            meta.lavashellHost = types.hosts.checkout;
          };
          repository-hooks = {
            type = "app";
            program = lib.getExe examples.packagedCrates.repository-hooks;
            meta.description = "Check a commit or a push against the rules of the repository";
            meta.lavashellHost = types.hosts.checkout;
          };
        };
      checks.${system} =
        examples.checks
        // aosp.packages
        // aosp.checks
        // web.checks
        // {
          dependencies = dependencies.check;
          draw-image-fuzz = import ./nix/cargo-fuzz-targets.nix {
            inherit pkgs rustPlatform root;
            cargoWorkspace = sources.cargoWorkspaces.drawImageFuzz;
          };
          hosting-protocol-fuzz = import ./nix/cargo-fuzz-targets.nix {
            inherit pkgs rustPlatform root;
            cargoWorkspace = sources.cargoWorkspaces.hostingProtocolFuzz;
          };
          reachability = reachability.gate;
          reachability-tool = reachability.tool;
          refresh-cargo-projections = projectionRefresh;
          rustfmt = import ./nix/rustfmt-check.nix { inherit pkgs root rust; };
        };
      devShells.${system} = import ./nix/dev-shells.nix { inherit pkgs assets rust; } // {
        aosp = aosp.shell;
        web = web.shell;
      };
      formatter.${system} = pkgs.nixfmt-tree;
    };
}
