# Browser

In a **local** space, open **Browser** from the utility strip or press
**Shift+U b** in Whistle. Restoring the panel never opens a browser.

## Use your regular browser on Linux

Click the [address field](images/browser/launcher.png), enter `example.com`
or `localhost:3000` and press **Enter**. In a running Chrome profile this
opens a [regular tab](images/browser/regular-tab.png) alongside your other
tabs. Chrome renders the page and uses its existing sign-ins and extensions.
No debugging connection or approval is needed. Click **Open**
with a blank address to launch the browser without a URL. Closing the
panel or Desktop leaves the browser open.

**Change** lists installed browsers and profiles. Choose **Configured
browser** to follow [`browser_external`](#open-in-another-browser), which
defaults to your system choice. Herdr checks a recognized `BROWSER` program
and then the desktop default. For other desktop entries, URLs go to
`xdg-open` and a blank address uses `gio launch` when available.

Herdr recognizes Chrome, Chromium, Brave, Edge, Vivaldi and Firefox on PATH.
For Chromium browsers **Current profile** follows the last-used profile.
Pick a [named profile](images/browser/selected-profile.png) to keep opening
it when you switch profiles in Chrome.
If a pinned profile disappears, choose another in Herdr. Firefox handles
its own profile selection. **Separate Herdr profile** creates a persistent
profile for that external browser under `data/browser/` in the app home.
The browser manages sign-ins and site data. Herdr asks Chromium browsers
to restore the previous session on startup.
This [local test page](images/browser/restored-profile.png) shows a
persistent cookie and local storage surviving a restart of both apps.

**Open Herdr links here** is off by default. Turn it on to send HTTP and
HTTPS links from terminals and Herdr views to this browser and profile.
For example, [pinning Profile 2 and enabling links](images/browser/link-routing.png)
keeps opening links in Profile 2 even if you last used Default in Chrome.
Custom terminal handlers still go first. File links and other schemes keep
their existing behavior. All local sessions share your selection and the
switch. They continue to work after restarting Desktop with the panel closed.

In Whistle, press **Enter** from the frame to select the address, then
**i** or **Enter** to type. Use **h/l** to move between the address and **Open**, and
**j/k** to move between options. Press **Enter** to activate your selection.
**Esc** leaves editing or dismisses the profile list.

If you still see the [previous panel](images/browser/previous-panel.png)
with **Preview** and no **Change** button after an upgrade, check which
Desktop build you installed and restart Desktop. At startup, Desktop updates
unmodified copies of the Browser mod and preserves local edits.

## Browse inside Herdr

Choose **WebKit panel** on Linux or **Open persistent browser** on macOS
and Windows, then enter an address in the native toolbar. This uses a
separate Herdr profile. Websites can keep you signed
in across closing the panel, restarting Desktop and rebooting. A site can
expire a session, issue only a session cookie or require a new sign-in.
The embedded browser doesn't import external profiles, save passwords
for autofill or restore the last page.

On Linux, choose [**Chrome preview**](desktop.md#browser) to start the
separate preview workflow. Leave passwords out of previews. Use **×**
to end an active preview and return to the launcher.

## Setup

### Linux X11

The native page is an X11 child of Desktop. No window manager rules,
Chrome connection, Node installation or browser extension are needed.
Use a normal graphical session with a session bus, a private
`XDG_RUNTIME_DIR` and WebKit's sandbox working. With XWayland available,
start Desktop with `env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET herdr-app`
to select X11. A native Wayland parent cannot host the X11 child.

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

On Linux, edit the [client shortcuts](desktop.md#change-client-shortcuts)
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

In a Linux Preview, the page also follows `address`, `reload`, `back`
and `forward`. Use the Whistle entry or cancel shortcut to leave page
input. Use **×** to end a Preview.

Click the page or press **i** or **Enter** in Browser navigation to focus
it again. If the OS reserves Ctrl+Space, click outside the browser.
Hiding the panel or switching spaces closes the page.
On narrow panels, the toolbar moves under the address. Enlarge the
panel if it is too small to display the browser.

On Windows press **Ctrl+F** with the page focused to use WebView2 Find.
Use **Clear** on Windows or **⋯** then **Clear** on Linux and macOS.
Confirm to remove site data from this Herdr profile,
including cookies, cache and local storage. Wait for confirmation. This
signs you out across all local spaces that share this app home. Other
profiles and external browsers are unaffected.

## Open in another browser

Use the external button beside the address to send the current page to
your default browser. To select a specific installed browser, add a
setting to `settings.json` and reopen the persistent browser.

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
cookies are transferred. The Linux `browser_use_chrome` preview setting
doesn't affect either native browsing or this action.

## Privacy and limits

The persistent browser accepts HTTP and HTTPS. Check the address before
signing in. HTTP is unencrypted. Some sites reject embedded browsers or
need features such as popup windows, downloads, file pickers, media
permissions or HTTP authentication. Use an external browser for those.

WebKit or WebView2 owns page input and site data. Herdr doesn't expose the page
or address to the control socket, GPUI snapshots or mod input APIs. A
desktop screenshot can still show the page. A site can store sensitive
data and trusted local programs can read files as you. Review the
[security boundary](security.md#persistent-browser).

On Linux the private profile is under
`$XDG_DATA_HOME/herdr-app/browser/<id>/` (normally
`~/.local/share/herdr-app/browser/<id>/`). On macOS WebKit manages its
named store. On Windows WebView2 stores its profile under
`%LOCALAPPDATA%\Herdr\Browser\<id>\`.
The identifier depends on the app home. Moving or replacing
that home can select a different profile. Treat this storage as sensitive
and keep it out of support bundles.
