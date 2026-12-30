# Toolchain for cross-compiling ao3reader for Kobo (arm-unknown-linux-gnueabihf).
#
#   nix-shell                 # host tools + cross gcc + rustup
#   ./build.sh                # -> target/arm-unknown-linux-gnueabihf/release/ao3reader
#   ./dist.sh                 # -> dist/ (drop-in .adds/ao3reader tree)
#
# The upstream scripts hard-code the Linaro tool-chain prefix
# (arm-linux-gnueabihf-*), so nixpkgs' cross gcc/binutils are also exposed
# under those names.
{ pkgs ? import <nixpkgs> { } }:

let
  inherit (pkgs) lib;

  # Rust target triple / nixpkgs cross prefix / prefix the scripts expect.
  rustTriple = "arm-unknown-linux-gnueabihf";
  nixTriple = "armv7l-unknown-linux-gnueabihf";
  linaroTriple = "arm-linux-gnueabihf";

  cross = pkgs.pkgsCross.armv7l-hf-multiplatform;

  # arm-linux-gnueabihf-{gcc,g++,ld,ar,as,strip,objdump,readelf} -> nixpkgs cross tools
  shims = pkgs.runCommand "kobo-toolchain-shims" {
    nativeBuildInputs = [ cross.stdenv.cc cross.binutils ];
  } ''
    mkdir -p "$out/bin"
    for tool in gcc g++ ld ar as strip objdump readelf; do
      src="$(command -v "${nixTriple}-$tool")"
      ln -s "$src" "$out/bin/${linaroTriple}-$tool"
    done
  '';

  hostTools = with pkgs; [
    wget curl git pkg-config unzip zip jq patchelf patch file cmake
    # rustup fetches nightly rustc/cargo and the armhf standard library on first use.
    rustup
  ];
in
pkgs.mkShell {
  packages = [ shims ] ++ hostTools ++ [
    cross.stdenv.cc
    cross.binutils
  ];

  shellHook = ''
    # Let cargo/cc-rs find the cross compiler and linker by the usual names.
    export CC_arm_unknown_linux_gnueabihf="${linaroTriple}-gcc"
    export CXX_arm_unknown_linux_gnueabihf="${linaroTriple}-g++"
    export CARGO_TARGET_ARM_UNKNOWN_LINUX_GNUEABIHF_LINKER="${linaroTriple}-gcc"

    # crates/core uses `#![feature(coverage_attribute)]`, which needs nightly.
    # Idempotent: installs the toolchain once, then only the armhf std.
    export RUSTUP_TOOLCHAIN=nightly
    rustup toolchain install nightly --profile minimal >/dev/null
    rustup target add ${rustTriple} >/dev/null
  '';
}
