{
  description = "Music Player";

  inputs = {
    nixpkgs.url = "nixpkgs/nixos-26.11";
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
        fenix-pkgs = fenix.packages.${system};
        toolchain = fenix-pkgs.stable.toolchain;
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

          # What WebKitGTK plays albums' video covers with, which are H.264 in MP4. Without them, its
          # web process stops working once there is a video on the page. bad has the H.264 parser.
          gst_all_1.gstreamer
          gst_all_1.gst-plugins-base
          gst_all_1.gst-plugins-good
          gst_all_1.gst-plugins-bad
          gst_all_1.gst-libav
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
        androidToolchain = fenix-pkgs.combine [
          toolchain
          fenix-pkgs.targets.aarch64-linux-android.stable.rust-std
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
        # Every crate in `Cargo.lock`, for Android builds, which read them from here in place of
        # crates.io, with tao patched by `patches/tao-0.34.8-android-wake.patch`. tao before 0.37.0
        # can lose the wake-ups that tell Android's event loop to run Dioxus, freezing the app's view,
        # and Dioxus 0.7 allows only tao 0.34. Source replacement, rather than a `[patch]`, keeps
        # `Cargo.lock` the same as for desktop builds, which don't need the fix. See
        # MILESTONES.md's milestone 19, "Android view freezing", for when to remove it.
        androidCrates =
          let
            crates = pkgs.rustPlatform.importCargoLock { lockFile = ./Cargo.lock; };
          in pkgs.runCommand "music-player-android-crates" { } ''
            mkdir $out
            for crate in ${crates}/*; do
              ln -s "$(readlink "$crate")" "$out/$(basename "$crate")"
            done
            # Cargo only compares the checksum of the crate as a whole, from `Cargo.lock`, so the
            # patched files can keep it.
            rm $out/tao-0.34.8
            cp -r --no-preserve=mode ${crates}/tao-0.34.8/ $out/tao-0.34.8
            patch -d $out/tao-0.34.8 -p1 < ${./patches/tao-0.34.8-android-wake.patch}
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
          # The icons that the app bundles, from `src/gui/components/icons.rs`.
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
            # Builds the APK, with the crates from `androidCrates`.
            #
            # libsqlite3-sys's build script copies its bindings from there, and the copy is read-only,
            # as everything in Nix's store is. It fails if it runs again, such as once `Cargo.lock`
            # has changed, unless it can write over its copy.
            build = androidCommand "android-build${suffix}" ''
              if [ -d target/aarch64-linux-android ]; then
                ${pkgs.findutils}/bin/find target/aarch64-linux-android \
                  -path '*/libsqlite3-sys/*/out/bindgen.rs' -exec chmod u+w {} +
              fi
              dx build --platform android --target aarch64-linux-android ${
                if profile == "release" then "--release" else ""} \
                --cargo-args='--config source.crates-io.replace-with=\"android-crates\" --config source.android-crates.directory=\"${androidCrates}\"' \
                "$@"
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
          # Links with the C compiler's linker, which Nix wraps to record where each library is, rather
          # than Rust's own LLD, which fenix's stable toolchain doesn't wrap. Without this, the binary
          # can't find its libraries outside the dev shell.
          RUSTFLAGS = "-C linker-features=-lld";
          postInstall = ''
            install -Dm644 ${./linux/music-player.desktop} $out/share/applications/music-player.desktop
          '';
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
