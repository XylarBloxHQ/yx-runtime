{
  description = "Plays Roblox on Linux with a launcher and a runtime of its own";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
    in
    {
      packages = nixpkgs.lib.genAttrs systems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          bloodVersion = "0.0.28";
          bloodArch = if system == "x86_64-linux" then "x86_64" else "arm64";
          bloodHashes = {
            x86_64-linux = "sha256-ZyL0jsBAcBdZXAU5aCB3EyOFYHcQ8WV+N2aISmSDNls=";
            aarch64-linux = "sha256-ZXYQ82osCwQUimUfLxMI9Y7zBOEfKZGkt+CtIgfbG84=";
          };
          blood = pkgs.stdenvNoCC.mkDerivation {
            pname = "blood";
            version = bloodVersion;
            src = pkgs.fetchurl {
              url = "https://github.com/anomalyco/blood/releases/download/v${bloodVersion}/blood-${bloodVersion}-linux-${bloodArch}.tar.gz";
              hash = bloodHashes.${system};
            };
            nativeBuildInputs = [ pkgs.autoPatchelfHook ];
            buildInputs = [ pkgs.stdenv.cc.cc.lib ];
            dontUnpack = true;
            installPhase = ''
              mkdir -p "$out"
              tar -xzf "$src" -C "$out"
            '';
          };
          libraries = with pkgs; [
            alsa-lib
            curl
            ffmpeg
            fontconfig
            freetype
            libGL
            libjpeg_turbo
            libwebp
            libx11
            libxcursor
            libxext
            libxi
            libxkbcommon
            libxrandr
            pipewire
            vulkan-loader
            wayland
            zlib
          ];
        in
        {
          default = pkgs.rustPlatform.buildRustPackage {
            pname = "yx";
            version = (fromTOML (builtins.readFile ./Cargo.toml)).package.version;
            src = self;
            cargoLock.lockFile = ./Cargo.lock;
            nativeBuildInputs = [ pkgs.clang ];
            env.YX_BUILD = self.shortRev or "nix";
            env.BLOOD = "${blood}/blood";
            env.BLOOD_CC = "${pkgs.clang}/bin/clang";
            preBuild = ''
              export BLOOD_CACHE_DIR="$TMPDIR/yx-blood-cache"
            '';
            doCheck = false;
            postFixup = ''
              patchelf --add-rpath ${pkgs.lib.makeLibraryPath libraries} $out/bin/yx
            '';
            meta = {
              mainProgram = "yx";
              license = pkgs.lib.licenses.mit;
              platforms = systems;
            };
          };
        }
      );
    };
}
