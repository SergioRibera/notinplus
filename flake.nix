{
  description = "notinplus — Crossplatform Note App";

  nixConfig = {
    extra-substituters = [ "https://cache.sergioribera.rs/main" ];
    extra-trusted-public-keys = [ "main:vFI3N1JP9edRFwBwdk9ebUKTIPWK9R1ECbkdA7Q593M=" ];
  };

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    nix-bundle-app = {
      url = "github:SergioRibera/nix-bundle-app";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      nixpkgs,
      flake-utils,
      rust-overlay,
      nix-bundle-app,
      ...
    }:
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        pkgs = import nixpkgs {
          inherit system;
          overlays = [
            (import rust-overlay)
            nix-bundle-app.overlays.default
          ];
          config = {
            allowUnfree = true;
            android_sdk.accept_license = true;
          };
        };
        lib = pkgs.lib;

        notinplus = import ./nix/package.nix {
          inherit
            pkgs
            lib
            system
            ;
        };
        inherit (notinplus) pname version;

        targets = import ./nix/targets.nix;
        bundler = pkgs.nixBundleApp;

        bundleId = "rs.sergioribera.notinplus";

        info = {
          name = pname;
          displayName = "NotIn Plus";
          icon = ./assets/brand/png/notinplus-tile-1024.png;
          inherit version;
          license = "MIT OR Apache-2.0";
          maintainer = "Sergio Ribera <contact@sergioribera.rs>";
          description = "Crossplatform Note App";
          summary = "Crossplatform note-taking app with handwriting and PDF annotation";
          homepage = "https://github.com/SergioRibera/notinplus";
          inherit bundleId;
          macos.minimumSystemVersion = "11.0";
          # Pinned so every future MSI upgrades the previous install.
          windows.upgradeCode = "19BFE419-C3D3-4DB6-BE04-BD4324279A4A";
          downloadUrl = "https://github.com/SergioRibera/notinplus/releases/download/v${version}";
          # Same table istmo-build turns into Android intent filters and iOS
          # document types, so the platforms never disagree.
          fileAssociations = map (t: {
            inherit (t) name;
            id = t.id or null;
            extensions = t.extensions or [ ];
            mimeTypes = t.mime_types or [ ];
            role = t.role or "viewer";
            rank = t.rank or "alternate";
            exported = t.exported or false;
            conformsTo = t.conforms_to or [ "public.data" ];
          }) ((builtins.fromTOML (builtins.readFile ./istmo.toml)).app.document_type or [ ]);
          # `notein://` links (MSI/NSIS `HKCR\notein`, `x-scheme-handler/notein`,
          # `CFBundleURLTypes`); Android declares it in its manifest.
          urlSchemes = [ { scheme = "notein"; } ];
          desktopEntries = [
            {
              name = "NotIn Plus";
              # Named after the bundle id: Wayland matches the window's app id
              # against it, and flatpak requires it.
              fileName = bundleId;
              # `%U`: links arrive as URLs, local files as paths or `file:` URLs.
              exec = "/opt/${pname}/bin/${pname} %U";
              categories = [
                "Office"
                "Utility"
              ];
              # Other programs may run what the manifest below lists.
              extra.Implements = [ "io.github.app_actions.Provider1" ];
            }
          ];
          extraFiles = {
            "/usr/share/app-actions/${bundleId}.json" = ./app-actions/${bundleId}.json;
            # Starts the app without a window when one of its actions runs.
            "/usr/share/dbus-1/services/${bundleId}.service" = ''
              [D-BUS Service]
              Name=${bundleId}
              Exec=/opt/${pname}/bin/${pname} --actions
            '';
          };
          flatpak = {
            runtimeVersion = "24.08";
            finishArgs = [
              "--share=ipc"
              "--share=network"
              "--socket=wayland"
              "--socket=fallback-x11"
              "--device=dri"
              "--talk-name=io.github.app_actions.Broker"
            ];
          };
        };

        # `tar.gz` → `tar_gz`: keeps attr names CLI-friendly (`.#bundle-tar_gz`).
        attrOf = format: lib.replaceStrings [ "." ] [ "_" ] format;

        # flatpak is a source kit finished by flatpak-builder in its own job,
        # so it's exposed as `flatpak-kit` instead of joining `bundles`.
        mkBundles =
          {
            drv,
            formats,
            info,
            name ? pname,
            target ? null,
          }:
          let
            built = lib.genAttrs (lib.remove "flatpak" formats) (
              format:
              bundler.bundle {
                inherit
                  drv
                  format
                  info
                  target
                  ;
              }
            );
          in
          lib.mapAttrs' (format: value: lib.nameValuePair "bundle-${attrOf format}" value) built
          // {
            bundles = pkgs.linkFarm "${name}-${info.version}-${system}-bundles" (
              lib.mapAttrsToList (name: path: { inherit name path; }) built
            );
          }
          // lib.optionalAttrs (builtins.elem "flatpak" formats) {
            flatpak-kit = bundler.bundle {
              inherit drv info target;
              format = "flatpak";
            };
          };

        nativeTarget = targets.desktop.${system} or null;
        nativeBundles = lib.optionalAttrs (nativeTarget != null && nativeTarget.kind == "nix") (mkBundles {
          drv = notinplus.unwrapped;
          inherit info;
          inherit (nativeTarget) formats;
        });

        # Windows: cross-built from Linux with LLVM against the MSVC SDK
        # (nix/windows.nix), then packaged by nix-bundle-app like any other
        # target. Only x86_64-linux hosts it.
        windows = import ./nix/windows.nix {
          inherit
            pkgs
            lib
            pname
            version
            ;
          inherit (notinplus) perCrate;
        };
        windowsBundles =
          let
            drv = windows.package;
          in
          lib.mapAttrs' (name: value: lib.nameValuePair "windows-${name}" value) (mkBundles {
            inherit drv info;
            inherit (targets.desktop.x86_64-windows) formats;
            target = {
              arch = "x86_64";
              os = "windows";
            };
          });

        # Android: Rust per ABI in Nix, Gradle packages it (nix/android.nix).
        # The NDK ships linux-x86_64 binaries only.
        android = import ./nix/android.nix {
          inherit
            pkgs
            lib
            pname
            version
            ;
          inherit (notinplus) perCrate;
        };

        # notin-relay: `.#relay`, `.#relay-bundles` (deb/rpm/tar.gz with a
        # systemd unit) and `.#relay-image` (OCI tarball for `docker load`).
        relay = import ./nix/relay.nix {
          inherit pkgs lib;
          inherit (notinplus) perCrate;
        };
        # notin-pack, the `.ntp` packaging tool for plugin authors
        # (nix/pack.nix): `.#notin-pack`, `.#notin-pack-bundles` (tar.gz), and
        # on x86_64-linux `.#notin-pack-windows-bundles` (zip).
        pack = import ./nix/pack.nix {
          inherit pkgs lib;
          inherit (notinplus.perCrate) cargoNix;
        };
        packWindows = import ./nix/pack.nix {
          inherit pkgs lib;
          inherit (windows) cargoNix;
          exe = "notin-pack.exe";
          built = "notin_pack.exe";
        };
        prefixed = prefix: lib.mapAttrs' (name: value: lib.nameValuePair "${prefix}-${name}" value);
        packPackages =
          prefixed "notin-pack" (mkBundles {
            inherit (pack) drv info;
            formats = [ "tar.gz" ];
            name = pack.pname;
          })
          // { notin-pack = pack.drv; }
          // lib.optionalAttrs (system == "x86_64-linux") (
            prefixed "notin-pack-windows" (mkBundles {
              inherit (packWindows) drv info;
              formats = [ "zip" ];
              name = packWindows.pname;
              target = {
                arch = "x86_64";
                os = "windows";
              };
            })
          );

        serverTarget = targets.server.${system} or null;
        relayPackages = lib.optionalAttrs (serverTarget != null) (
          lib.mapAttrs' (name: value: lib.nameValuePair "relay-${name}" value) (mkBundles {
            inherit (relay) drv info;
            inherit (serverTarget) formats;
            name = relay.pname;
          })
          // {
            relay = relay.drv;
            relay-image = relay.image;
          }
        );

        matrix =
          let
            entries = lib.mapAttrsToList (system: t: t // { inherit system; }) targets.desktop;
          in
          builtins.toJSON {
            server = lib.mapAttrsToList (system: t: {
              inherit system;
              inherit (t) runner dockerArch;
            }) targets.server;
            nix = map (t: { inherit (t) system runner; }) (builtins.filter (t: t.kind == "nix") entries);
            cross = map (t: { inherit (t) system runner; }) (builtins.filter (t: t.kind == "cross") entries);
            android.abis = lib.concatStringsSep "," targets.android.abis;
          };
      in
      {
        packages = {
          default = notinplus.wrapped;
          ${pname} = notinplus.wrapped;
          "${pname}-unwrapped" = notinplus.unwrapped;
        }
        // nativeBundles
        // lib.optionalAttrs (system == "x86_64-linux") (
          windowsBundles
          // {
            "${pname}-windows" = windows.package;
            windows-sdk = windows.xwinSdk;
            android-jniLibs = android.jniLibs;
            android-gradle = android.gradle;
          }
        )
        // relayPackages
        // packPackages;

        devShells.android = android.devShell;

        apps.matrix = {
          type = "app";
          program = toString (pkgs.writeShellScript "notinplus-matrix" "echo '${matrix}'");
        };

        # Devshell — bring `just`, wayland/x11 dev libs for the desktop shell,
        # and the utilities the mobile builds shell out to.
        devShells.default = pkgs.mkShell {
          packages = with pkgs; [
            just
            gcc
            dioxus-cli
            pkg-config
            libGL
            wayland
            libxkbcommon

            libX11
            libXcursor
            libXrandr
            libXi

            # istmo-pen's Linux backend pulls `input` + `libudev-sys`
            # unconditionally on this target — provide both so cargo
            # can link the plugin without hunting for system libs.
            libinput
            udev
            # The camera plugin binds V4L2 headers with bindgen.
            llvmPackages.libclang.lib
            # freya-skia links against system freetype/fontconfig.
            freetype
            fontconfig
            # freya-pdf loads libpdfium at runtime via
            # `Pdfium::bind_to_system_library`. The upstream
            # `pdfium` derivation ships the prebuilt shared
            # library that pdfium-render expects.
            pdfium
            # Android tooling normally comes from Android Studio / a Docker image;
            # keep this shell focused on desktop dev + cargo.
            # iOS builds require Xcode + xcodegen on a macOS host.
          ];
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (
            with pkgs;
            [
              libGL
              wayland
              libxkbcommon
              libX11
              libXcursor
              libXrandr
              libXi
              libinput
              udev
              freetype
              fontconfig
              pdfium
            ]
          );
          LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
          # Build scripts load that libclang, so they must link against
          # this shell's glibc: name the compiler and cargo's host linker
          # explicitly instead of trusting whatever `cc` the PATH offers.
          CC = "${pkgs.stdenv.cc}/bin/cc";
          CXX = "${pkgs.stdenv.cc}/bin/c++";
          "CARGO_TARGET_${
            pkgs.lib.toUpper (builtins.replaceStrings [ "-" ] [ "_" ] pkgs.stdenv.hostPlatform.rust.rustcTarget)
          }_LINKER" =
            "${pkgs.stdenv.cc}/bin/cc";
        };

        formatter = pkgs.nixfmt-rfc-style;
      }
    );
}
