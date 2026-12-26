# Install Speech2Text

[Application overview and usage](README.md) · [Build and package from source](BUILD_FROM_SOURCE.md)

Use packages from the project's [GitHub Releases](https://github.com/DavideCamino/Speech_to_text_multiplatform/releases). If a release has no package for your platform, follow the source-build guide; the presence of packaging scripts does not mean a published binary is available. The usage and saved-data sections describe Speech2Text **2.5.0**. If you are using an older release, refer to the documentation from its release tag.

The packaged targets are **Linux x86_64** and **Windows 10/11 x86_64**, with CPU and Vulkan support. Vulkan needs a compatible GPU and current vendor drivers; CPU mode remains available. Models are not included. You do not need Rust, Python, a Vulkan SDK, or a separate GTK installation to use the Windows package; Flatpak obtains its runtime separately.

Checksums detect corruption, not publisher identity independently of the download source. These packages are unsigned; do not disable security protection to run an unexpected or blocked download.

## Linux: Flatpak

### One-time Flatpak setup

If this is your first time using Flatpak, install it with your distribution's package manager. For example:

```sh
# Ubuntu / Debian
sudo apt install flatpak

# Arch Linux
sudo pacman -S flatpak
```

Add Flathub for the required runtime if it is not already configured for your user:

```sh
flatpak remote-add --user --if-not-exists flathub \
  https://flathub.org/repo/flathub.flatpakrepo
```

### Download and verify the bundle

Download `Speech2Text-x86_64.flatpak` and `SHA256SUMS` from the same release. In the download directory, verify the bundle before installing:

```sh
sha256sum --check SHA256SUMS
```

### Install Speech2Text

**This is the only command that installs Speech2Text.** Run it from the folder containing the downloaded bundle:

```sh
flatpak install --user ./Speech2Text-x86_64.flatpak
```

Accept installation of the required runtime if prompted.

### Launch Speech2Text

Open **Speech2Text** from your desktop application launcher, or run:

```sh
flatpak run io.github.davidecamino.Speech2Text
```

If this is your first Flatpak setup and Speech2Text does not appear in the launcher, log out and back in.

This is a **sideloaded bundle**, not a Flathub application. The sandbox uses desktop file portals, PulseAudio access for microphones, and GPU access. It does not request unrestricted access to your home directory. Keep your desktop portal services and graphics drivers working and up to date; NVIDIA also uses Vulkan in this package, not CUDA.

### Update or uninstall

When Speech2Text finds a newer stable release at startup, **Open Release Page** opens it in your browser. Download and verify the new bundle, then install it with the same `flatpak install --user ./Speech2Text-x86_64.flatpak` command and accept the update prompt. The application does not install Linux updates itself. Runtime updates can be installed with:

```sh
flatpak update --user
```

Remove the app with:

```sh
flatpak uninstall --user io.github.davidecamino.Speech2Text
```

Do not add `--delete-data` unless you intend to remove the app's saved settings and downloaded models too.

## Windows: installer

1. Download `Speech2Text-<version>-windows-x86_64-setup.exe` and `Speech2Text-installer.sha256` from the same release.
2. Optionally verify the installer in PowerShell from the download directory:

   ```powershell
   $entry = ((Get-Content ./Speech2Text-installer.sha256).Trim() -split '\s+', 2)
   (Get-FileHash -LiteralPath $entry[1] -Algorithm SHA256).Hash -eq $entry[0]
   ```

   The result must be `True`. Use the release's exact filename if checking manually.
3. Run the installer. It installs for the current user, by default under `%LOCALAPPDATA%\Programs\Speech2Text`, without requiring administrator installation. It creates a Start Menu entry and offers an optional desktop shortcut.
4. Launch **Speech2Text** from the Start Menu. A console window remains open for diagnostics; this is expected.
5. For recording, enable microphone access for desktop applications in Windows privacy settings.

The installer bundles the GTK runtime and Vulkan loader, **not a GPU driver**. No MSYS2 installation is needed on the target machine. If acceleration is unavailable, disable **Hardware acceleration** in Settings.

### Update or uninstall

When Speech2Text finds a newer stable release at startup, click **Update**. The app downloads and verifies the official setup, offers to save any unsaved work, then closes and starts the installer. Windows may warn or block installation because the setup is unsigned. The app does not override those checks or restart the computer. Open Speech2Text again when installation finishes.

If only **Open Release Page** is available or the update fails, you can still close the app and run the newer installer manually. Remove Speech2Text through Windows **Settings → Apps** or its uninstaller. Uninstallation leaves preferences and downloaded models in your profile.

### Optional portable ZIP

If you prefer not to install, download `Speech2Text-windows-x86_64.zip` and its matching `.sha256` file. Extract the **entire** archive and run `Speech2Text/Start-Speech2Text.cmd`. Do not launch inside the ZIP or copy only the executable. The portable package still stores preferences and models in your user profile, not beside the launcher. **Open Release Page** opens newer releases in your browser; download and extract the new ZIP manually.

## First launch

Open **Settings → Speech to Text → Local Whisper model**, download a model or select an existing whisper.cpp `.bin` file, then choose a language and open an audio file. Start with Tiny or Base and CPU mode if you are unsure about hardware support. See [Usage](README.md#usage) for recording, editing, subtitle export, and optional LLM rewriting.

## Saved data

Default locations:

| Platform | Settings | Downloaded models |
| --- | --- | --- |
| Linux Flatpak | `~/.var/app/io.github.davidecamino.Speech2Text/config/speech2text/settings.json` | `~/.var/app/io.github.davidecamino.Speech2Text/data/speech2text/models/` |
| Linux native build | `~/.config/speech2text/settings.json` | `~/.local/share/speech2text/models/` |
| Windows | `%APPDATA%\Speech2Text\config\settings.json` | `%APPDATA%\Speech2Text\data\models\` |

Native Linux paths respect `XDG_CONFIG_HOME` and `XDG_DATA_HOME`. Models selected with **Use Original** stay at their original location. Exports go to your selected destination.

If `settings.json` contains invalid preferences, the app starts with defaults and shows the path of the backup in a sibling `settings-unreadable-*` directory. If the file can't be read or backed up, the app leaves it untouched and won't save over it. These backups can contain unencrypted prompts.

Choosing **Autosave & Close** stores `recovery.json` in the data folder (alongside the `models` directory):

- Linux Flatpak: `~/.var/app/io.github.davidecamino.Speech2Text/data/speech2text/recovery.json`
- Linux native build: `~/.local/share/speech2text/recovery.json`
- Windows: `%APPDATA%\Speech2Text\data\recovery.json`

This temporary file contains unencrypted transcript/rewrite text, prompts, original subtitles, and unsaved-state information—not audio or authentication tokens. The next launch deletes it after successful restoration. If the file is unreadable, the app tries to move it into a unique `recovery-unreadable-*` backup directory beside `recovery.json` and shows the backup path. If it cannot move the file, it leaves the original in place and will not overwrite it with a new autosave. This is not periodic autosaving or crash recovery.

Older Windows builds used `%APPDATA%\Davide Camino\Speech2Text\`. There is no automatic migration: with the app closed, copy the old `config` and `data` folders into `%APPDATA%\Speech2Text\` if needed, backing up any existing files first. Reselect the model afterward if its saved path points to the old folder.

The Windows launcher also maintains a regenerable image-loader cache under `%LOCALAPPDATA%\io.github.davidecamino.Speech2Text\cache`.

## Troubleshooting

- **No model selected:** select or download one in Settings; packages do not contain models.
- **Microphone missing:** check OS permissions, choose the correct input, and use **Refresh** after device changes.
- **Slow recording or queue overflow:** try Tiny, a faster GPU backend, or file transcription instead.
- **GPU errors:** update the vendor driver or switch to CPU. Installing a Vulkan SDK is not required to run packaged builds.
- **Flatpak file dialog issues:** check your desktop's portal backend. Choose files through the app's file chooser rather than granting broad filesystem permissions.
- **Windows startup errors:** retain the console message and inspect the package's `runtime-manifest.json` and `licenses/msys2-packages.txt`.

Report the app version, OS, installation method, and relevant errors in [GitHub Issues](https://github.com/DavideCamino/Speech_to_text_multiplatform/issues). Do not include private audio, transcripts, prompts, or authentication tokens without reviewing them first.
