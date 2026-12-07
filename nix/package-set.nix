# SPDX-License-Identifier: GPL-3.0-only
{ nixpkgs, system }:
let
  pkgs = import nixpkgs {
    inherit system;
    config = {
      android_sdk.accept_license = true;
      allowUnfreePredicate = package: package.meta or null == pkgs.androidenv.meta;
    };
  };
in
pkgs
