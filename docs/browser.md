# Browser

In a local space, press **Shift+U b** in Whistle or click **Browser**.
The browser opens [inside Herdr](images/browser/new-tab.png). Opening
from Whistle keeps the panel selected. Press **i** to browse or **e** to
edit the address. Try `example.com` or `localhost:3000` and press **Enter**.
Clicking Browser from terminal TYPE focuses the new tab directly.
Returning to a running Browser brings back that space's tabs.

On Linux X11 Herdr hosts a new window of your configured browser. The
browser renders the page, runs extensions and handles its own tabs.
For example, **Ctrl+T** opens [another Chrome tab](images/browser/two-tabs.png)
in the same panel.
Existing windows stay separate. There is no Chrome setup, screen stream
or remote debugging connection. **Ctrl+Space** returns to
[Whistle navigation](images/browser/inside-herdr.png). Press
**e** to [select the browser's address bar](images/browser/edit-address.png)
or use the browser's normal shortcuts while the page has focus.

For [fullscreen](images/whistle/browser-fullscreen.png) on Linux, press
**Ctrl+Space** from the page, then **f**. The browser keeps its own tabs
and toolbar. Use **Enter** to resume browsing or **e** to edit the address.
Return to Whistle and press **f** or **Esc** to restore the
[same tabs in the panel](images/whistle/browser-panel.png).

## Profiles and links

On Linux click [**Settings** below the browser](images/browser/settings.png).
Use **j/k** and **Enter** to choose an option. **Esc** closes the dialog
and leaves your tabs open. Profile changes apply on the next launch.
If the browser is closed or failed to start, use **⋯** by the
[address field](images/browser/address.png). From the panel frame, use
**Enter**, **l**, **Enter**.

- **Configured browser** follows [`browser_external`](#open-in-another-browser).
  With the default `system`, Herdr checks `BROWSER` and the XDG default.
  If that application is unrecognized, choose an installed browser.
- **Change** lists Chrome, Chromium, Brave, Edge, Vivaldi and [Firefox](images/browser/firefox.png)
  when available on PATH. **Current profile** follows the last-used
  Chromium profile or Firefox's default. Pin a named Chromium profile
  to keep using it when you switch profiles elsewhere.
- **Separate Herdr profile** keeps browser data under `data/browser/`
  in the app home. **WebKit** offers the built-in Linux web view with
  its own storage. macOS and Windows use their built-in web views.
- [**Open links in Herdr**](images/browser/link-routing.png) defaults to
  off. Enable it to open HTTP and HTTPS links from local terminals and
  views in the panel, even when closed. Custom terminal handlers go
  first. Other schemes keep their normal behavior. Opening a routed
  link over a running browser keeps the earlier view underneath.
  Close the new view with **Ctrl+W** to return to the earlier one.

These settings apply across local spaces and restarts. The browser
manages cookies, logins and site storage according to your profile
settings. This [local test](images/browser/restored-profile.png) shows
a persistent cookie and local storage after restarting both applications.

On Linux X11 each local space keeps its own browser window. Switching
to another utility or [another space](images/browser/second-space.png)
hides the window, including its tabs and unfinished forms. Return to
Browser to continue. Pages can keep running in the background. Windows
using the same profile share site data.

Choose **Done** or close Browser to close that space's browser window.
Closing the space closes its window too. Quitting Herdr closes all its
browser windows. Herdr doesn't save addresses or reopen tabs on startup.

If you still see the old launch controls after upgrading, check the
installed Desktop revision and fully restart Desktop. On startup,
Desktop updates unmodified installed add-ons and preserves local edits.

## Setup

### Linux X11

Desktop and the selected browser must share an X11 display. The panel
uses Python 3 and python-xlib. For the optional WebKit view, also use
a graphical session with a session bus, private `XDG_RUNTIME_DIR` and
the WebKitGTK runtime. A native Wayland parent cannot host an X11 child.
With XWayland available, start Desktop with
`env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET herdr-app` to select X11.

On **NixOS**, build the optional runtime from this checkout and make
`herdr-webkit-python` visible on the PATH that launches Desktop. With
Desktop already installed, you can try the runtime from the checkout.

```sh
nix build .#browser-runtime
nix shell .#browser-runtime -c herdr-app
```

For a declarative install, add the runtime to your NixOS configuration
or Home Manager packages. Use the actual path to the checkout or copy
[the expression](../distribution/browser-runtime.nix) into your config.

```nix
environment.systemPackages = [
  (pkgs.callPackage ./herdr-app/distribution/browser-runtime.nix { })
];
```

The wrapper uses Python with PyGObject and python-xlib and supplies GTK 3,
WebKitGTK 4.1, schemas, icons and networking modules. Keep user namespaces
and the WebKit sandbox available. Resolve sandbox startup errors before
using the browser. Do not disable sandboxing.

On other Linux distributions, install the equivalent packages for the
`python3` on Desktop's PATH. On Debian, use the system packages.

```sh
sudo apt install python3-gi python3-xlib gir1.2-gtk-3.0 gir1.2-webkit2-4.1 \
  glib-networking bubblewrap xdg-dbus-proxy xdg-utils
```

Use system or packaged Python modules. The helper ignores the Python user
site and inherited `PYTHONPATH`. Check the imports with
`python3 -s -c 'import Xlib, gi; gi.require_version("WebKit2", "4.1")'`.
If the profile is busy, close the other browser using the same Herdr home.

### macOS

The native panel uses AppKit and WKWebView with a named website data store
on macOS 14 or newer. No additional browser runtime is required. Building
from source needs a current macOS SDK. The native macOS UI has not been
verified on a Mac.

### Windows

Use a current [Microsoft Edge WebView2 Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/#download).
It comes with Windows 11 and many Windows 10 installations. If Desktop
asks for WebView2, install or update the Evergreen Runtime and reopen
Browser. The Windows build includes the SDK loader. It uses a separate
native child window in the panel. You do not need to start Edge or sign
in to an Edge profile. If the Herdr profile is busy, close the other
Browser panel using the same app home first.

The Windows Rust code has been cross-checked against the MSVC target.
The native Windows UI still needs verification on a Windows desktop.

## Controls

| Action | Linux and Windows | macOS |
| --- | --- | --- |
| Focus the address | Ctrl+L | ⌘L |
| Back / forward | Alt+Left / Alt+Right | ⌘[ / ⌘] |
| Reload or stop | Ctrl+R | ⌘R |
| Find in page | Ctrl+F | ⌘F |
| Return to Whistle | Ctrl+Space | Ctrl+Space |
| Close the page | Ctrl+W or **Done** | ⌘W or **Done** |

For Linux WebKit, edit the [client shortcuts](desktop.md#change-client-shortcuts)
to change the toolbar even while the browser is open. For example, use
**F6** for the address and **F7** for Find with

```toml
[browser]
address = ["f6"]
search = ["f7"]
```

The other toolbar actions are `back`, `forward`, `reload` and `close`.
The toolbar inherits `desktop.whistle` to leave, `dialog.cancel` to
dismiss, and `widgets.input.submit` and `shift-submit` in the address
and Find fields. Those inherited keys take priority over browser actions.
Page forms keep their own submit behavior. Press **?** in Whistle to see
active shortcuts.

In a regular Linux browser, the browser handles its own shortcuts. Herdr
reserves `desktop.whistle` for leaving it. **e** follows `actions.edit`,
the same shortcut used in Spaces. In a form, ordinary letters type text.

After **Ctrl+Space**, **h** moves to the terminal and **k** to the utility
strip. When Browser sits below the terminal, **k** returns to the terminal
and **h** goes to Spaces. Press **x** to close the selected panel.
Click the page or press **i** to focus it again. If the OS reserves
Ctrl+Space, click outside the browser.
The built-in WebKit and WebView2 views close when you leave the panel
or switch spaces.
On narrow panels, the WebKit toolbar moves under the address. Enlarge the
panel if it is too small to display the browser.

To [resize the utility](images/browser/resize.png), press **Ctrl+Space**
from the page, then **r**. **h/l** move the divider left and right.
When Browser sits below your terminal, use **k/j** to move the divider
up and down. Press **Ctrl+Space** again to finish. You can also drag
the divider.

On Windows press **Ctrl+F** with the page focused to use WebView2 Find.
Use **Clear** on Windows or **⋯** then **Clear** on Linux and macOS.
Confirm to remove site data from this Herdr profile,
including cookies, cache and local storage. Wait for confirmation. This
signs you out across all local spaces that share this app home. Other
profiles and external browsers are unaffected.

## Open in another browser

In WebKit and WebView2 the external button sends the current page to
your default browser. To choose another application, add a setting to
`settings.json` and reopen the view. This also sets **Configured browser**
for the Linux X11 panel, where `system` resolves the default browser
before embedding it. The table shows programs used by the external button.

```json
{ "browser_external": "firefox" }
```

| Value | Linux program | macOS application |
| --- | --- | --- |
| `system` (default) | `xdg-open` | Default browser |
| `chrome` | `google-chrome` | Google Chrome |
| `chromium` | `chromium` | Chromium |
| `firefox` | `firefox` | Firefox |
| `brave` | `brave-browser` | Brave |
| `edge` | `microsoft-edge` | Microsoft Edge |
| `safari` | Unavailable | Safari |

On Windows, `system` uses the default browser. The named choices above
except `safari` look for standard installations under Program Files,
Program Files (x86) or Local AppData. Choose `system` for custom locations.

The other application opens with its own sign-ins, settings and extensions.
This shares the full address, including any query or fragment. No Herdr
cookies are transferred.

## Privacy and limits

The Herdr address field and routed links accept HTTP and HTTPS.
The browser's own address bar also supports its normal search and
navigation features. Check the address before
signing in. HTTP is unencrypted. Some sites reject WebKit or WebView2 or
need features such as popup windows, downloads, file pickers, media
permissions or HTTP authentication. Use an external browser for those.

WebKit or WebView2 owns page input and site data. Herdr doesn't expose the page
or address to the control socket, GPUI snapshots or mod input APIs. A
desktop screenshot can still show the page. A site can store sensitive
data and trusted local programs can read files as you. Review the
[security boundary](security.md#persistent-browser).

On Linux the WebKit profile is under
`$XDG_DATA_HOME/herdr-app/browser/<id>/` (normally
`~/.local/share/herdr-app/browser/<id>/`). On macOS WebKit manages its
named store. On Windows WebView2 stores its profile under
`%LOCALAPPDATA%\Herdr\Browser\<id>\`.
The identifier depends on the app home. Moving or replacing
that home can select a different profile. Treat this storage as sensitive
and keep it out of support bundles.
