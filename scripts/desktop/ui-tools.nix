# The isolated UI suites need an external Core and Worktrunk with JSON approvals.
# Keep both on the test shell's PATH, outside the installed app and default shell.
{ fetchurl, runCommand, stdenvNoCC }:
let
  inherit (stdenvNoCC.hostPlatform) system;
  arch = stdenvNoCC.hostPlatform.parsed.cpu.name;
  core = fetchurl {
    url = "https://releases.herdr.dev/core/0.1.23/herdr-core-linux-${arch}.tar.gz";
    sha256 = {
      x86_64-linux = "c2779a183d8dae5183e08a3492b7fcb24e95d5da26386428365a884a9c02066d";
      aarch64-linux = "7ea2d4a3ed1d5b8b93331f72666aabf6e219dc73c1791a84ab4ff4a6ef93483d";
    }.${system};
  };
  archive = "worktrunk-${arch}-unknown-linux-musl";
  worktrunk = fetchurl {
    url = "https://github.com/max-sixty/worktrunk/releases/download/v0.85.1/${archive}.tar.xz";
    sha256 = {
      x86_64-linux = "abda9cc2e5f1193d3634def3c4da0bddcfe00c5c223bd79824f3b4122c9b8122";
      aarch64-linux = "359e36e01b95b9ae4d52fef8ecc53d91b628a4e133a231dc636c990dd20c25fb";
    }.${system};
  };
in
runCommand "herdr-ui-tools" { } ''
  mkdir -p "$out/bin" "$out/share/licenses"/{core,worktrunk}
  tar xzf ${core} -C "$out/bin" herdr-core
  ln -s herdr-core "$out/bin/hc"
  tar xzf ${core} -C "$out/share/licenses/core" LICENSE THIRD-PARTY-NOTICES
  tar xJf ${worktrunk} -C "$out/bin" --strip-components=1 ${archive}/wt
  tar xJf ${worktrunk} -C "$out/share/licenses/worktrunk" --strip-components=1 ${archive}/LICENSE-{APACHE,MIT}
''
