# Install beside Herdr with pkgs.callPackage ./browser-runtime.nix { }.
# The app embeds the script. Only this process needs GTK's typelib paths,
# schema and GIO modules; leave Desktop and the user's python3 untouched.
{
  lib,
  stdenvNoCC,
  runtimeShell,
  python3,
  gobject-introspection,
  wrapGAppsHook3,
  gtk3,
  webkitgtk_4_1,
  glib-networking,
  gsettings-desktop-schemas,
  adwaita-icon-theme,
  xdg-utils,
}:
let
  python = python3.withPackages (ps: [
    ps.pygobject3
    ps.xlib
  ]);
in
stdenvNoCC.mkDerivation {
  name = "herdr-browser-runtime";
  dontUnpack = true;
  nativeBuildInputs = [
    gobject-introspection
    wrapGAppsHook3
  ];
  buildInputs = [
    gtk3
    webkitgtk_4_1
    glib-networking
    gsettings-desktop-schemas
    adwaita-icon-theme
  ];
  installPhase = ''
    mkdir -p "$out/bin"
    cat > "$out/bin/herdr-webkit-python" <<'EOF'
    #!${runtimeShell}
    exec ${python}/bin/python3 "$@"
    EOF
    chmod +x "$out/bin/herdr-webkit-python"
  '';
  preFixup = ''
    gappsWrapperArgs+=(--prefix PATH : ${lib.makeBinPath [ xdg-utils ]})
  '';
}
