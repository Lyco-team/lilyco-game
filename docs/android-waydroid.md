# Android / Waydroid smoke test

`tests/waydroid-smoke.sh` drives the Lilyco Game dashboard end to end on a real
Android 13 Waydroid container through the native `org.lilyco.webview` app. It
checks that the dashboard loads, the MJPEG live frame renders, a touch button
press reaches the managed RPG Maker game, and `/api/game/runtime` reports the
correct RGSS generation. Screenshots are saved as evidence.

## Requirements

- Linux host with a working Waydroid container (`waydroid`, `adb`, passwordless
  `sudo` for root access inside the container).
- The `org.lilyco.webview` APK installed in Waydroid. This app stores its
  registry in `shared_prefs/apps.xml` and accepts loopback HTTP dashboards.
- A built `target/debug/lgame` and a filled game config. Copy
  `config/game.example.toml`, set absolute paths for `source`, `engine`, `rtp`,
  `session` and `rapid`, and export `LGAME_CONFIG=/path/to/game.toml`.

## Run

```sh
LGAME_CONFIG=/absolute/path/to/game.toml ./tests/waydroid-smoke.sh
```

Optional environment overrides:

| Variable | Default | Purpose |
| --- | --- | --- |
| `DASHBOARD_URL` | `http://127.0.0.1:8428/` | URL registered in the webview app and forwarded with `adb reverse`. |
| `WAYDROID_ADB` | `192.168.240.112:5555` | adb target of the Waydroid container. |
| `WEBVIEW_PKG` | `org.lilyco.webview` | Webview app package name. |
| `SCREENSHOT_DIR` | `target/waydroid` | Where PNG evidence is written. |
| `CONFIRM_TAP` | unset | Set to `1` to tap the on-screen 确定 button after launch. |
| `LAUNCH_X` / `LAUNCH_Y` | `2133` / `492` | Physical screen coordinates of the dashboard 启动游戏 button. |
| `CONFIRM_X` / `CONFIRM_Y` | `2680` / `973` | Physical screen coordinates of the on-screen 确定 button. |

The script starts the Waydroid session if needed, unfreezes the container,
sets up `adb reverse`, starts `lgame --native --dashboard`, registers the
dashboard in the webview app registry, launches the app, and captures
screenshots with device-side `screencap` + `adb pull`. It intentionally avoids
`adb exec-out screencap` and `uiautomator`, which hang on the Waydroid graphics
stack.

## What a passing run looks like

- The app list shows a **Lilyco Game** card pointing at the dashboard URL.
- The dashboard renders the configured game name and RGSS version (for
  example `blacksouls` / `RGSS3`), the control panel, the on-screen D-pad and
  the 确定 / 返回 buttons.
- The 实时画面 panel shows the game's current MJPEG frame (for example the
  BLACK SOULS II title screen) with a `640×480 · 实时推送` label.
- Tapping 确定 in the page moves the game from `Scene_Title` to `Scene_Map`,
  visible in `/api/status` and in the live frame.
- `/api/game/runtime` returns the RGSS generation and the script/data/archive
  file names used by the configured game.

A manual run of the same flow on 2026-12-04 produced screenshots of the app
list, dashboard, live title screen and in-game map. All API assertions passed.
