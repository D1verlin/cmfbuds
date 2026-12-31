# CMF Buds for RustyFiles

A native Rust + Win32 battery widget and Active Noise Cancellation (ANC) controller for **CMF Buds Pro 2** (and compatible Nothing Ear devices), designed for the **RustyFiles Dock** (with automatic fallback to the Windows 11 taskbar).

![CMF Buds Dark](docs/flyout-dark.png)
![CMF Buds Light](docs/flyout-light.png)

## Features

- **RustyFiles Dock integration**: Detects RustyFiles Dock islands and unified bar, aligns inline on the left or right, follows dock auto-hide and resize via a scoped `SetWinEventHook`, and hides during fullscreen apps. Falls back to the Windows taskbar when the Dock is not running.
- **Live `look.json` following**: Follows RustyFiles' theme (`light`, `dark`, `black`), colors, accent, font, text scaling (`text_percent`), and interface language (19 languages: EN, RU, TR, UK, DE, FR, ES, PT, IT, PL, NL, ZH-Hans, ZH-Hant, JA, KO, AR, HI, ID, VI) in real time.
- **Battery monitoring**: Live Left, Right, and Charging Case battery levels with charging indicators (`⚡`) over local Bluetooth Classic RFCOMM (channel 15).
- **ANC control**: Switch between **ANC**, **Transparent**, and **Off** directly from the RustyFiles-styled Control Flyout.
- **Single-instance & lightweight**: Pure Rust + Win32/Direct2D/DirectWrite (~600 KB single executable with procedural Direct2D vector icons, zero third-party assets, 0% idle CPU).

## Privacy & Network

- **Zero network requests.** All communication happens locally over Bluetooth Classic RFCOMM between Windows and your paired earbuds.
- No telemetry, no self-updater (updates are managed exclusively by RustyFiles).
- Settings are stored locally in `%APPDATA%\cmfbuds\settings.toml` (or `%RUSTYFILES_CONFIG_DIR%\cmfbuds\settings.toml`) and remain there after removal.
- Autostart (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\cmfbuds`) is **off by default** and only enabled when toggled by the user in the right-click menu. Running `cmfbuds.exe --uninstall` cleanly removes the autostart entry and stops any running instance.

## Usage

- **Left-click** the Dock pill (or press **Open** in RustyFiles › Settings › Add-ons) to toggle the battery & ANC flyout.
- **Right-click** the Dock pill for options: Dock position (`Left` / `Right`), `Show Case Battery`, `Hide When Disconnected`, `Follow RustyFiles Look`, `Start with Windows`, `Reconnect & Sync`, and `Quit`.

## Build from source

Requires Rust stable (2024 edition) on Windows:

```powershell
cargo test
cargo build --release
```

## License

MIT — see [LICENSE](LICENSE).
