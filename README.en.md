<p align="center">
  <img src="art/icons/AEiOU.png" width="96" height="96" alt="AEiOU icon">
</p>

<h1 align="center">AEiOU</h1>

<p align="center">
  <a href="README.md" lang="zh-Hans">简体中文</a> / <strong>English</strong>
</p>

<p align="center">
  <strong>Check device details and back up your iPhone or iPad on Windows.</strong><br>
  Connect over USB to see the model, OS version, battery level, and backup history.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-x64-0078D4?style=flat-square" alt="Windows x64">
  <img src="https://img.shields.io/badge/USB-iPhone_%7C_iPad-357763?style=flat-square" alt="USB: iPhone / iPad">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--or--later-4B5563?style=flat-square" alt="GPL-3.0-or-later"></a>
</p>

<p align="center">
  <a href="#your-first-backup"><strong>First backup</strong></a> &nbsp;/&nbsp;
  <a href="#development-preview">Development preview</a> &nbsp;/&nbsp;
  <a href="#build-from-source">Build from source</a> &nbsp;/&nbsp;
  <a href="https://github.com/KamiyaShizumi/AEiOU/releases">Releases</a>
</p>

## Your first backup

The [Windows preview, 0.0.0.013](https://github.com/KamiyaShizumi/AEiOU/releases/tag/0.0.0.013), creates unencrypted local backups over USB. It uses Apple Mobile Device Service and WebView2.

1. **Connect your device.** Plug in your iPhone or iPad with a USB data cable and unlock it. The first time, pair it through Apple Devices or iTunes on Windows and tap **Trust** on the device.
2. **Select the device.** Open AEiOU, choose **Refresh devices**, and check the model and OS version in the overview.
3. **Start a full backup.** Select **Full backup** in the backups view. The task history shows progress and verification results.

Next time, choose **Incremental backup** for the same device. AEiOU copies the previous backup and applies changes to the new copy. This keeps both snapshots, so leave enough disk space for the additional copy.

## Development preview

The [0.7.0.005 Windows x64 installer](https://github.com/KamiyaShizumi/AEiOU/releases/tag/0.7.0.005) adds calendar browsing and ICS export. Calendar export was tested on Windows with both encrypted and unencrypted synthetic backups. Real-device and real-backup compatibility still needs wider testing.

| Task | In the candidate build |
| --- | --- |
| Browse a backup calendar | Filter events by date and export one or several eligible events to an ICS file. |
| Find a recording | Search Voice Memos by filename, listen to a recording, or export several original M4A files together. |
| Sort through photos | Preview photos in an album, select across pages, and export the originals in one batch. |
| Look up messages or contacts | Browse messages, attachments, and call history. Find contacts by phone number or email and export them as vCard or CSV. |
| Check your Home Screen | Review the Dock, pages, and folders. Check each installed app’s name, version, and bundle ID. |
| Check a USB connection | Compare the current link speed with the device’s reported capability and see which port type Windows detects. |

To browse an encrypted backup, unlock it with the password originally set for that backup. Exports are stored in plaintext. Choose a protected destination for files containing private information.

## Build from source

Follow the [Windows x64 build guide](docs/BUILD.md) to prepare Python, Node.js 24, Rust MSVC, Visual Studio C++ Build Tools, and WebView2. At the repository root, run:

```powershell
npm.cmd --prefix frontend ci
python -B -m scripts.build_desktop
```

Launch `AEiOU.exe` from the build folder. For a browser preview, run `npm.cmd --prefix frontend run dev` to try connecting, disconnecting, and backing up a simulated device.

[Documentation](docs/README.md) / [Development and tests](docs/DEVELOPMENT.md) / [API and prototype](docs/API.md) / [Product specification](SPEC.md) / [App icon](art/icons/README.md)

## License

Copyright (C) 2026 [KamiyaShizumi](https://github.com/KamiyaShizumi) AEiOU is licensed under the [GNU General Public License, version 3 or (at your option) any later version](LICENSE) (`GPL-3.0-or-later`).

[Copyright](COPYRIGHT)
