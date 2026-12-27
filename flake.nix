{
  description = "Herdr Desktop development (Linux)";

  # Rust 1.95 and Zig 0.16, matching the native CI jobs.
  inputs.nixpkgs.url = "https://releases.nixos.org/nixos/26.05/nixos-26.05.12400.da6dc0e7b260/nixexprs.tar.zst";

  outputs =
    { nixpkgs, ... }:
    let
      checkTools = pkgs: with pkgs; [
        biome
        cargo-machete
        just
        lefthook
        nodejs_24
      ];
      forLinux = nixpkgs.lib.genAttrs [
        "x86_64-linux"
        "aarch64-linux"
      ];
    in
    {
      # Optional runtime for the persistent X11 browser. Keep the WebKit
      # closure out of the default development shell and ordinary builds.
      packages = forLinux (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
        in
        {
          browser-runtime = pkgs.callPackage ./distribution/browser-runtime.nix { };
          # CI keeps its platform compiler, linker and graphics libraries.
          check-tools = pkgs.buildEnv {
            name = "herdr-check-tools";
            paths = checkTools pkgs;
            pathsToLink = [ "/bin" ];
          };
        }
      );

      devShells = forLinux (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          # The shell fixtures clear PATH and exercise Ubuntu's absolute paths.
          # Give Cargo's test binaries those paths without changing the host.
          testRunner = pkgs.writeShellScript "herdr-test-runner" ''
            exec ${pkgs.bubblewrap}/bin/bwrap --dev-bind / / \
              --tmpfs /bin \
              --symlink ${pkgs.bashInteractive}/bin/bash /bin/bash \
              --symlink ${pkgs.dash}/bin/dash /bin/sh \
              --ro-bind ${pkgs.coreutils}/bin /usr/bin -- "$@"
          '';
          # NixOS 26.05's Bun 1.3 cannot read this repo's v2 lockfile.
          ciBun = pkgs.bun.overrideAttrs (
            final: _: {
              version = "1.4.4";
              src = pkgs.fetchurl {
                url = "https://github.com/oven-sh/bun/releases/download/bun-v${final.version}/bun-linux-${
                  if system == "x86_64-linux" then "x64" else "aarch64"
                }.zip";
                hash =
                  {
                    x86_64-linux = "sha256-v4zL+ysLgBWeD5ptFcVTF63YB3U028YTCj7bUvzLOVw=";
                    aarch64-linux = "sha256-uqa7NvUdblhWHgK76oJQOKnfRU9nPW13bou/hvjHhQ4=";
                  }
                  .${system};
              };
            }
          );
        in
        rec {
          ui = default.overrideAttrs (prev: {
            nativeBuildInputs = [ (pkgs.callPackage ./scripts/desktop/ui-tools.nix { }) ] ++ prev.nativeBuildInputs;
          });
          default = pkgs.mkShell {
            packages = with pkgs; checkTools pkgs ++ [
              cargo
              rustc
              rustfmt
              clippy
              zig_0_16
              clang
              rustPlatform.bindgenHook
              pkg-config
              ciBun
              git
              jq
              (python3.withPackages (ps: [ ps.xlib ]))
              direnv
              weston
              xwayland
              xorg-server
              xauth
              neovim-unwrapped
              imagemagick
              uv
              util-linux
            ];
            buildInputs = with pkgs; [
              fontconfig
              freetype
              libxcb
              libxkbcommon
              wayland
              zstd
            ];
            shellHook = ''
              # Discover lavapipe alongside any hardware drivers for headless tests.
              export VK_ADD_DRIVER_FILES="''${VK_ADD_DRIVER_FILES:+$VK_ADD_DRIVER_FILES:}${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.${pkgs.stdenv.hostPlatform.parsed.cpu.name}.json"
              if [[ -e /etc/NIXOS ]]; then
                export CARGO_TARGET_${pkgs.lib.toUpper pkgs.stdenv.hostPlatform.parsed.cpu.name}_UNKNOWN_LINUX_GNU_RUNNER=${testRunner}
              fi
            '';
            ZSTD_SYS_USE_PKG_CONFIG = "1";
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (
              with pkgs;
              [
                libglvnd
                libxkbcommon
                vulkan-loader
                wayland
              ]
            );
          };
        }
      );
    };
}
