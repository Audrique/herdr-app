---
name: herdr-ui-check
description: Verify a Herdr desktop UI change on Linux using headless smoke or a private named sandbox. Use for window, layout, rendering and interaction regressions.
metadata:
  scope: repository
---

# Verify a desktop UI change

After [setup](../../../DEVELOPMENT.md#first-checkout), enter `nix develop .#ui`
for pinned Core and Worktrunk on Linux. Define the starting state, user action
and observable result. Choose the smallest check that can demonstrate them.

- For **startup or terminal integration** run `just smoke`. [The smoke script](../../../scripts/desktop/smoke)
  checks the active tab and pane, Core output, PNG capture and window errors.
  A valid PNG does not prove the pixels are correct.
- For **Whistle, Spaces, popups, outlines, upgrades and closes** run `just test-ui`
  in the UI shell. It rebuilds before running [scripts/desktop-ui/test](../../../scripts/desktop-ui/test).
  [Select the relevant suites](../../../DEVELOPMENT.md#desktop-interaction-tests),
  e.g. `just test-ui --first-session --overlay-feedback`. On failure, inspect
  the reported scenario line and saved PNG, status and Whistle snapshots.
  The private Xvfb driver verifies its server and window before sending input.
  Never redirect it to a desktop display. For focus regressions, assert both
  the expected edit and the absence of terminal bytes (see [input safety](../../../scripts/desktop-ui/input/safety.sh)).
  For scrolling and clamping, use the driver's `resize` and check the visible
  outline **before** activation (see [Space forms](../../../scripts/desktop-ui/workspaces/space-forms.sh)).
  The selection in shared state can precede the next paint. For clicks or
  screenshots that depend on the new geometry, [wait for the drawn row](../../../scripts/desktop-ui/utilities/prs.sh)
  so slow renderers don't capture or activate the previous one.
- For **other appearance or interaction** use [scripts/desktop/sandbox](../../../scripts/desktop/sandbox).
  Adapt this Bash block from the repository root. Keep all steps in one subshell.
  Reserve a fresh name and private window home before arming cleanup.

```bash
(
  set -euo pipefail
  hc --version
  unset HERDR_APP_BIN CARGO_TARGET_DIR DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XAUTHORITY DBUS_SESSION_BUS_ADDRESS
  root=$(mktemp -d /var/tmp/herdr-app-ui-XXXXXXXXXX)
  export HERDR_APP_SANDBOX=${root#/var/tmp/herdr-app-}
  export HERDR_APP_SANDBOX_USER_HOME="$root/user" XDG_RUNTIME_DIR="$root"
  export XDG_CONFIG_HOME="$root/config" XDG_DATA_HOME="$root/data" XDG_CACHE_HOME="$root/cache"
  trap 'scripts/desktop/sandbox down' EXIT
  trap 'exit 1' HUP INT TERM
  scripts/desktop/sandbox up
  scripts/desktop/sandbox status
  # Insert the scoped action and assertions here, before down deletes evidence.
  scripts/desktop/sandbox status | jq -e '.errors == []'
)
```

After startup, prefix every control, screenshot, Core and input command with
`scripts/desktop/sandbox` (e.g. `scripts/desktop/sandbox shot` or `scripts/desktop/sandbox hc ls`). Never automate a real display or control an
unscoped app or Core. If isolation is uncertain, stop and report the gap.

A fresh home may show `frame-welcome`. Check `overlays` before sending input.
Poll `status` with a deadline for the expected focus
or layout, inspect `shot` for clipping or overlap, and check `log` for failures.
Report the action, observed result, cleanup outcome and anything unverified.
