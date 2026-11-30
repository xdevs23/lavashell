# SPDX-License-Identifier: GPL-3.0-only
{ pkgs }:
{
  libraries = with pkgs; [
    fontconfig
    wayland
    libxkbcommon
    vulkan-loader
  ];
}
