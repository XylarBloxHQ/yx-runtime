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
            env.YX_BUILD = self.shortRev or "nix";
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
