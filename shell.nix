let
  rustOverlay = import (builtins.fetchTarball {
    url = "https://github.com/oxalica/rust-overlay/archive/master.tar.gz";
  });
  pkgs = import <nixpkgs> { overlays = [ rustOverlay ]; };
  rust = pkgs.rust-bin.stable.latest.default.override {
    extensions = [ "rust-src" "rustfmt" "clippy" ];
  };
in
pkgs.mkShell {
  nativeBuildInputs = with pkgs; [
    pkg-config
    cargo-tauri
    rust
  ];

  buildInputs = with pkgs; [
    webkitgtk_4_1
    libsoup_3
    glib
    gtk3
    openssl
    dbus
  ];

  shellHook = ''
    export PKG_CONFIG_PATH="${pkgs.webkitgtk_4_1.dev}/lib/pkgconfig:${pkgs.libsoup_3.dev}/lib/pkgconfig:$PKG_CONFIG_PATH"
    # GTK/webkit dlopen() their siblings by bare name, so rpath doesn't help —
    # make them findable at runtime when the binary is launched from this shell.
    export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath [
      pkgs.gtk3
      pkgs.webkitgtk_4_1
      pkgs.glib
      pkgs.libsoup_3
      pkgs.gdk-pixbuf
      pkgs.pango
      pkgs.cairo
      pkgs.atk
      pkgs.harfbuzz
      pkgs.dbus
      pkgs.openssl
      pkgs.xorg.libX11
      pkgs.xorg.libXcursor
      pkgs.xorg.libXrandr
      pkgs.xorg.libXi
    ]}:$LD_LIBRARY_PATH"
    # webkit2gtk crashes on Wayland with "Error 71 (Protocol error)" because
    # of a DMABUF-renderer clash on Nvidia / certain compositors. Disable it.
    export WEBKIT_DISABLE_DMABUF_RENDERER=1
    # Compositing path also trips under some driver combos; the fallback is
    # fine for our UI.
    export WEBKIT_DISABLE_COMPOSITING_MODE=1
  '';
}
