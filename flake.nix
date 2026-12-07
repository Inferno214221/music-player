{
  description = "Music Player";

  inputs = {
    nixpkgs.url = "nixpkgs/nixos-26.05";
    flake-utils.url = "github:numtide/flake-utils";

    fenix = {
      url = "github:nix-community/fenix";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    naersk-pkg = {
      url = "github:nix-community/naersk";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, flake-utils, fenix, naersk-pkg, ... }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        overlays = [ fenix.overlays.default ];
        pkgs = import nixpkgs {
          inherit system overlays;
        };
        toolchain = fenix.packages.${system}.fromToolchainFile {
          file = ./rust-toolchain.toml;
          sha256 = "sha256-Y7Q5o/eN4OOuwJ9W8XbLXVXkJEMxJg6RZz99pEEe8jg=";
        };
        naersk = pkgs.callPackage naersk-pkg {
          cargo = toolchain;
          rustc = toolchain;
        };
        inputsRun = with pkgs; [
          openssl
          sqlite

          alsa-lib
          # cpal's PipeWire backend, and rtkit's real-time priority for the audio thread, over D-Bus.
          pipewire
          dbus

          # Don't add glibc: in LD_LIBRARY_PATH, it crashes programs built with any other version.
          cairo
          gdk-pixbuf
          glib
          gtk3
          libsoup_3
          webkitgtk_4_1
          xdotool
        ];
        inputsCompile = with pkgs; [
          toolchain
          pkg-config
          gcc
          makeWrapper
          git
          cmake
          # libclang, for the bindings that the pipewire crate generates.
          rustPlatform.bindgenHook
        ] ++ inputsRun;
        inputsDev = with pkgs; [
          cargo-expand
          cargo-public-api
          # rust-analyzer-nightly
          cargo-llvm-cov
          diesel-cli
          dioxus-cli
        ] ++ inputsCompile;
        LD_LIBRARY_PATH = nixpkgs.lib.makeLibraryPath inputsRun;
      in with pkgs; rec
      {
        devShells.default = mkShell {
          inherit LD_LIBRARY_PATH;

          nativeBuildInputs = inputsDev;

          DATABASE_URL = "/home/inferno214221/projects/owned/music-player/main.sqlite";
        };
      }
    );
}
