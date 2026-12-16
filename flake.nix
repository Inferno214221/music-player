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
        toolchainFile = {
          file = ./rust-toolchain.toml;
          sha256 = "sha256-HFQQkUqtj6HNdKJPcKX6quYNasriQ7s1tgYJ2TSCSGM=";
        };
        toolchain = fenix.packages.${system}.fromToolchainFile toolchainFile;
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
          # The same channel as `rust-toolchain.toml`, whose manifest has the same hash.
          (fenix.packages.${system}.targets.aarch64-linux-android.fromToolchainName {
            name = (builtins.fromTOML (builtins.readFile toolchainFile.file)).toolchain.channel;
            inherit (toolchainFile) sha256;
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
        # What building for Android needs, for the Android shell and its commands.
        androidInputs = [
          androidToolchain
          android.androidsdk
          androidPkgs.jdk17
          pkgs.dioxus-cli
          pkgs.git
          # For build scripts, which run on the build machine.
          pkgs.stdenv.cc
        ];
        androidEnv = {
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
        # Commands for Android, which are the flake's apps, and are in the Android shell. Each sets up
        # the same environment as the shell, so that it works outside it, and runs from the
        # repository's root.
        androidCommand = name: script: pkgs.writeShellScriptBin name ''
          set -e
          export PATH=${pkgs.lib.makeBinPath androidInputs}:$PATH
          ${pkgs.lib.concatLines (pkgs.lib.mapAttrsToList
            (name: value: "export ${name}=${pkgs.lib.escapeShellArg value}") androidEnv)}
          cd "$(git rev-parse --show-toplevel)"
          ${script}
        '';
        # Opens the app on the phone.
        androidLaunch = androidCommand "android-launch" ''
          adb shell monkey -p com.inferno214221.musicplayer -c android.intent.category.LAUNCHER 1 > /dev/null
        '';
        # Building, installing, and both then opening the app, for a profile, `debug` or `release`,
        # whose commands end in `-release`. Either way, dx packages the APK as Gradle's debug
        # variant, signed with the debug key, so `--release` only builds the Rust in release, and
        # either APK installs over the other.
        androidProfileCommands = profile:
          let
            suffix = if profile == "release" then "-release" else "";
            # Builds the APK.
            build = androidCommand "android-build${suffix}" ''
              dx build --platform android --target aarch64-linux-android ${
                if profile == "release" then "--release" else ""} "$@"
            '';
            # Installs the APK on the phone connected over USB, keeping the app's data.
            install = androidCommand "android-install${suffix}" ''
              adb install -r target/dx/music-player/${profile}/android/app/app/build/outputs/apk/debug/app-debug.apk
            '';
            # Builds the APK, installs it and opens the app, stopping at the first that fails.
            all = androidCommand "android${suffix}" ''
              ${build}/bin/android-build${suffix} "$@"
              ${install}/bin/android-install${suffix}
              ${androidLaunch}/bin/android-launch
            '';
          in {
            "android-build${suffix}" = build;
            "android-install${suffix}" = install;
            "android${suffix}" = all;
          };
        androidCommands = { android-launch = androidLaunch; }
          // androidProfileCommands "debug"
          // androidProfileCommands "release";

        # Only what the Linux build reads, so that the music, `target` and the rest aren't copied.
        linuxSrc = pkgs.lib.fileset.toSource {
          root = ./.;
          fileset = pkgs.lib.fileset.unions [
            ./Cargo.toml
            ./Cargo.lock
            ./build.rs
            ./src
            ./migrations
          ];
        };
      in with pkgs; rec
      {
        # `nix build`, for the Linux app, in release.
        packages.default = naersk.buildPackage {
          pname = "music-player";
          src = linuxSrc;
          nativeBuildInputs = [
            # Sets up GTK's and WebKitGTK's environment, such as their settings' schemas.
            wrapGAppsHook3
          ] ++ inputsCompile;
          buildInputs = inputsRun;
        };

        # `nix run`, for the Linux app, and `nix run .#android-build`, `.#android-install` and
        # `.#android-launch`, or `.#android` for all three, and the same ending in `-release`.
        apps = {
          default = {
            type = "app";
            program = "${packages.default}/bin/music-player";
          };
        } // builtins.mapAttrs (name: command: {
          type = "app";
          program = "${command}/bin/${name}";
        }) androidCommands;

        devShells.default = mkShell {
          inherit LD_LIBRARY_PATH;

          nativeBuildInputs = inputsDev;
        };

        # `nix develop .#android`, for building for Android with `dx`, or checking with
        # `cargo check --target aarch64-linux-android`. `android-build`, `android-install` and
        # `android-launch` build the APK, install it on the phone and open the app, as the apps do,
        # with `-release` variants of all but `android-launch`.
        devShells.android = mkShell ({
          nativeBuildInputs = androidInputs ++ builtins.attrValues androidCommands;
        } // androidEnv);
      }
    );
}
