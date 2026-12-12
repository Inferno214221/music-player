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

        # The Android SDK is unfree, and its licence has to be accepted, so only the Android shell
        # uses this.
        androidPkgs = import nixpkgs {
          inherit system;
          config = {
            allowUnfree = true;
            android_sdk.accept_license = true;
          };
        };
        # dx's Gradle template targets SDK 34, with the Android Gradle plugin 8.7.
        android = androidPkgs.androidenv.composeAndroidPackages {
          platformVersions = [ "34" "35" ];
          buildToolsVersions = [ "34.0.0" "35.0.0" ];
          includeNDK = true;
          includeEmulator = false;
          includeSystemImages = false;
        };
        androidSdk = "${android.androidsdk}/libexec/android-sdk";
        # The NDK's compilers, for Android 8, the oldest with AAudio, which cpal links to.
        androidNdkBin = "${androidSdk}/ndk-bundle/toolchains/llvm/prebuilt/linux-x86_64/bin";
        androidClang = "${androidNdkBin}/aarch64-linux-android26-clang";
        # The same toolchain, with the standard library for 64-bit ARM Android.
        androidToolchain = fenix.packages.${system}.combine [
          toolchain
          # The same channel as `rust-toolchain.toml`.
          (fenix.packages.${system}.targets.aarch64-linux-android.toolchainOf {
            channel = "nightly";
            date = "2026-08-24";
            sha256 = "sha256-Y7Q5o/eN4OOuwJ9W8XbLXVXkJEMxJg6RZz99pEEe8jg=";
          }).rust-std
        ];
        # Papirus-Dark's symbolic icons, the theme used on the desktop, in one directory by name, for
        # the app to bundle the ones it uses on Android. The 16 px ones are what GTK finds on desktops.
        papirusSymbolic = pkgs.runCommand "papirus-dark-symbolic" { } ''
          mkdir $out
          for icon in ${pkgs.papirus-icon-theme}/share/icons/Papirus-Dark/16x16/symbolic/*/*.svg; do
            name=$(basename "$icon")
            [ -e "$out/$name" ] || ln -s "$icon" "$out/$name"
          done
        '';
        # Commands for the Android shell, rather than aliases, so that they work in any shell. Each
        # runs from the repository's root.
        androidCommand = name: script: pkgs.writeShellScriptBin name ''
          set -e
          cd "$(git rev-parse --show-toplevel)"
          ${script}
        '';
        androidCommands = [
          # Builds the APK.
          (androidCommand "android-build" ''
            dx build --platform android --target aarch64-linux-android "$@"
          '')
          # Installs the APK on the phone connected over USB, keeping the app's data.
          (androidCommand "android-install" ''
            adb install -r target/dx/music-player/debug/android/app/app/build/outputs/apk/debug/app-debug.apk
          '')
          # Opens the app on the phone.
          (androidCommand "android-launch" ''
            adb shell monkey -p com.inferno214221.musicplayer -c android.intent.category.LAUNCHER 1 > /dev/null
          '')
        ];
      in with pkgs; rec
      {
        devShells.default = mkShell {
          inherit LD_LIBRARY_PATH;

          nativeBuildInputs = inputsDev;

          DATABASE_URL = "/home/inferno214221/projects/owned/music-player/main.sqlite";
        };

        # `nix develop .#android`, for building for Android with `dx`, or checking with
        # `cargo check --target aarch64-linux-android`. `android-build`, `android-install` and
        # `android-launch` build the APK, install it on the phone and open the app.
        devShells.android = mkShell {
          nativeBuildInputs = [
            androidToolchain
            android.androidsdk
            androidPkgs.jdk17
            dioxus-cli
            git
          ] ++ androidCommands;

          ANDROID_HOME = androidSdk;
          ANDROID_SDK_ROOT = androidSdk;
          ANDROID_NDK_HOME = "${androidSdk}/ndk-bundle";
          JAVA_HOME = androidPkgs.jdk17.home;
          # Gradle downloads its own aapt2, which is built for other Linux distributions.
          GRADLE_OPTS = "-Dorg.gradle.project.android.aapt2FromMavenOverride=${androidSdk}/build-tools/34.0.0/aapt2";
          # For Cargo alone, as dx sets its own. C code, such as SQLite's, is built with the NDK.
          CC_aarch64_linux_android = androidClang;
          AR_aarch64_linux_android = "${androidNdkBin}/llvm-ar";
          CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = androidClang;
          # The icons that the app bundles, from `src/gui/icons.rs`.
          PAPIRUS_SYMBOLIC = papirusSymbolic;
        };
      }
    );
}
