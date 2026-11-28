# SPDX-License-Identifier: GPL-3.0-only
{ pkgs }:
let
  inherit (pkgs) lib;
  lock = builtins.fromJSON (builtins.readFile ../examples/package-lock.json);
  dependencies = lib.filterAttrs (name: _: lib.hasPrefix "node_modules/" name) lock.packages;
  install =
    name: package:
    let
      archive = pkgs.fetchurl {
        url = package.resolved;
        hash = package.integrity;
      };
    in
    ''
      mkdir -p "$out/${name}"
      tar -xzf ${archive} --strip-components=1 -C "$out/${name}"
    '';
  fetchStaticNotoSansFace =
    face: hash:
    pkgs.fetchurl {
      url = "https://raw.githubusercontent.com/notofonts/notofonts.github.io/noto-monthly-release-2026.09.01/fonts/NotoSans/unhinted/ttf/NotoSans-${face}.ttf";
      inherit hash;
    };
  staticNotoSansFaces = lib.mapAttrsToList fetchStaticNotoSansFace {
    Regular = "sha256-85YanN4BbUGkh5rs2hR006Nta/VPoORkPeApzCJIsOg=";
    Bold = "sha256-h8sthEcqfWbaZZ7ke2zblVIybowSgkUjHxkbasclKdk=";
  };
in
rec {
  nodeModules = pkgs.runCommand "lavashell-example-assets" { } (
    lib.concatStrings (lib.mapAttrsToList install dependencies)
  );
  lucide = pkgs.fetchzip {
    name = "lucide-static-1.56.0";
    url = "https://registry.npmjs.org/lucide-static/-/lucide-static-1.56.0.tgz";
    hash = "sha256-RF+BW52TOushmSHo3NZbfn1f/wDzWlz3Hr623GM0a0k=";
  };
  latinime = pkgs.fetchgit {
    name = "latinime-afe0d5c";
    url = "https://android.googlesource.com/platform/packages/inputmethods/LatinIME";
    rev = "afe0d5c261c3a0c88b38894981a7b332da93e7dd";
    sparseCheckout = [
      "java/res/values"
      "java/res/xml"
      "tools/make-keyboard-text/res"
    ];
    hash = "sha256-Tbri4Lqp8ge2I9woIsUjzYSziRVd4ojSJrwOvcTqKf8=";
  };
  unicodeNameAliases = pkgs.fetchurl {
    url = "https://www.unicode.org/Public/18.0.0/ucd/NameAliases.txt";
    hash = "sha256-PVz15GiQGwgM2ZrfIjAGG3SAg3Bf5jPbQ6yLc+x6E9o=";
  };
  environment = {
    LAVASHELL_EXAMPLE_NODE_MODULES = "${nodeModules}/node_modules";
    LAVASHELL_LATINIME = "${latinime}";
    LAVASHELL_LUCIDE = "${lucide}";
    LAVASHELL_UNICODE_NAME_ALIASES = "${unicodeNameAliases}";
  };
  testEnvironment = {
    LAVASHELL_TEST_FONT = "${pkgs.noto-fonts}/share/fonts/noto/NotoSans.ttf";
    LAVASHELL_TEST_STATIC_FONTS = lib.concatStringsSep ":" staticNotoSansFaces;
    VK_DRIVER_FILES = "${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.${pkgs.stdenv.hostPlatform.parsed.cpu.name}.json";
  };
  vulkanLayerPath = "${pkgs.vulkan-validation-layers}/share/vulkan/explicit_layer.d";
  validationEnvironment = {
    VK_LAYER_PATH = vulkanLayerPath;
    VK_INSTANCE_LAYERS = "VK_LAYER_KHRONOS_validation";
    VK_LAYER_ENABLES = "VK_VALIDATION_FEATURE_ENABLE_SYNCHRONIZATION_VALIDATION_EXT";
  };
  waylandEnvironment = {
    LAVASHELL_HYPRLAND_PROTOCOLS = "${pkgs.hyprland-protocols}";
    LAVASHELL_XKB_CONFIG_ROOT = "${pkgs.xkeyboard-config}/share/X11/xkb";
  };
}
