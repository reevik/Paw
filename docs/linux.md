# Paw on Linux

Paw runs on Linux (Ubuntu 22.04 or later, x86_64 and arm64; other distributions with WebKitGTK 4.1 should work too). Each release has a `.deb` and a `.tar.gz` for both architectures.

```sh
sudo apt install ./Paw_1.2.1_amd64.deb
```

The `.deb` brings what Paw needs along: WebKitGTK, bubblewrap (for the [sandbox](sandbox.md#on-linux)), xdg-utils and the tray icon's library. The `.tar.gz` holds the binary, its icon and a `.desktop` file; its README says where to put them.

## What differs from macOS

- **Keys.** Ctrl does what ⌘ does on macOS: Ctrl+T for a new tab, Ctrl+D to split, Ctrl+1–9 for a tab. ⌘W (close tab) is **Ctrl+Shift+W**, because Ctrl+W deletes a word in the prompt; the ⌃⌘ keys (the sidebar, the right panel) and ⌥⌘ arrows (between panes) are **Ctrl+Alt**. Settings › Keys shows and records Linux's keys (the Super key shows as Super).
- **Window.** A normal window with your desktop's title bar and a menu bar (Paw, File, View, Factory, Window, Help). There's no see-through or frosted blur, so Settings › Appearance › Opacity doesn't change the window. The menu has no Edit menu: copy, paste and undo are the usual Ctrl keys.
- **Sandbox.** bubblewrap and Landlock instead of macOS's sandbox. With the network off, a command can't reach `localhost` either, and "only these programs" allows them where Paw finds them (your `PATH` and the usual places), not anywhere by name. On Ubuntu 24.04 bubblewrap needs an AppArmor profile Ubuntu ships but leaves off. See [Sandbox › On Linux](sandbox.md#on-linux).
- **Sign-ins and keys** are in the desktop's keyring (the Secret Service: GNOME Keyring or KWallet) instead of the Keychain, under the same names (`net.reevik.paw`, and `net.reevik.paw.dev` with `PAW_CONFIG_DIR`).
- **Other apps' sign-ins.** On macOS Paw can use the keys and sign-ins Claude Code and GitHub Copilot CLI keep in the Keychain. On Linux it doesn't look for them yet: sign in or add a key in Settings, or set `ANTHROPIC_API_KEY` in your shell.
- **Notifications** go to your desktop's notification server; a click on one brings Paw's window up.
- **The tray icon** (the menu bar's 🐾 on macOS) needs a desktop that shows tray icons: KDE and most others do; GNOME needs the AppIndicator extension (Ubuntu's comes with it). Without one, Paw keeps running when you close its window; start it again to bring the window back.
- **Trash.** Deleting a factory moves it to your desktop's Trash (where the file manager can restore it).
- **Show in folder** opens the file manager at the file through its FileManager1 interface (Files, Dolphin, Nemo…); one without it opens the folder.
- **Updates.** Check for Updates points you to the `.deb` or the `.tar.gz` (whichever you installed) for your machine; install it as you did the first one.
- **Shell.** Tabs run your login shell when it's zsh or bash, else bash (Ubuntu comes without zsh).

## Building it on GitHub

The **Linux build** workflow (`.github/workflows/linux.yml`) builds Paw for x86_64 and arm64, runs the Rust tests and the sandbox's checks, and keeps the `.deb` and the `.tar.gz` as the run's artifacts (`Paw-linux-x86_64`, `Paw-linux-aarch64`). Start it from the Actions tab (**Run workflow**, on any branch), or with `gh workflow run linux.yml --ref <branch>`. A release runs it too and adds the files to the release.

## Building it from a Mac

Tauri can't build Linux apps from macOS, so `paw/scripts/linux/build.sh` builds in an Ubuntu container (Docker, or Podman with `PAW_DOCKER=podman`):

```sh
paw/scripts/linux/build.sh test      # the Rust tests, then the sandbox's checks
paw/scripts/linux/build.sh package   # the .deb and the .tar.gz, in paw/src-tauri/target/linux-dist
```

The sandbox's checks (`sandbox-check.sh`) run commands through Paw's sandbox for real: writes outside the project, the network when it's off, and unlisted programs must fail. Docker Desktop's kernel has no Landlock, so there the "only these programs" checks fail (closed: nothing runs); Podman's virtual machine runs Fedora's kernel, which has it.
