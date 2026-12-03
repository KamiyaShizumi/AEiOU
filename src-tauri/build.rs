// SPDX-License-Identifier: GPL-3.0-or-later

fn main() {
    let commands = tauri_build::AppManifest::new().commands(&[
        "desktop_status",
        "desktop_snapshot",
        "begin_backup",
        "cancel_backup",
        "finish_desktop_smoke",
        "open_developer_profile",
    ]);
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(commands)
            .windows_attributes(
                tauri_build::WindowsAttributes::new()
                    .window_icon_path("../art/icons/AEiOU.ico"),
            ),
    ).expect("prepare AEiOU desktop application");
}
