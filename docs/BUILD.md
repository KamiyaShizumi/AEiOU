# AEiOU 构建与安装研究

## Windows 原生开发构建

```powershell
python -B -m scripts.build_desktop
```

在项目根目录的 Windows 桌面会话运行。需要 Windows x64、Node 24 和已按 `frontend/package-lock.json` 准备的依赖、Rust x64 MSVC、Visual Studio C++ Build Tools 和 WebView2 Runtime。本机通过用户 PATH 使用 Rustup 的共享版本 shared-msvc-1.100.1，内容为官方 Rust 1.100.1 x64 MSVC。新设备用 Rustup 准备同目标的版本，从 Visual Studio 开发命令行核对 cargo -V、rustc -vV 和 Windows SDK，再运行上述构建。

构建脚本为 `ios-core` 的传递依赖 AWS-LC 应用 MSVC C11、UTF-8 及其包内汇编选项，并绕过该依赖在长路径下编译失败的可选抖动熵模块。AEiOU 的设备 TLS 显式选用 rustls 的 ring 提供程序。

备份日历使用锁定的 Jiff 0.2.46、jiff-core 0.1.8、jiff-tzdb-platform 0.1.3 和 jiff-tzdb 0.1.10。Windows 从编译时带入的时区数据解析已知 IANA 时区，无需联网查询。各 crate 声明 Unlicense 或 MIT，本构建保留 MIT 声明。 [Jiff 项目](https://github.com/BurntSushi/jiff) / [MIT 声明](third-party/JIFF-LICENSE-MIT)

旧项目目录保留离线 Cargo 下载缓存，但编译器改由共享安装提供。npm 使用账户原生下载缓存，node_modules 和 Cargo 输出仍留在项目内，按锁文件验证。运行依赖使用设备的 WebView2。此设备的旧 Cargo 缓存按原项目源地址组织。离线复验可设 CARGO_NET_OFFLINE=true，再运行 python -B .work/crates-https-build.py，让已有的本机辅助脚本为该进程选中原缓存。新设备按锁文件准备依赖。

原生版单独构建前端资源并嵌入 Tauri。它与 Python 技术原型共用本地版本计数器，使用同一个四段版本及 UTC 编译周。构建时把相同版本的四段数值分别写入关于页和 Windows 固定版本资源。通过 WebView2 IPC 冒烟检查后，仅替换开发目录里的对应构建文件。数据和 WebView2 配置位于 EXE 同级的 `data/`。设备通信和备份能力按各自里程碑验证。

展开的开发包固定保存在 `build/AEiOU-Unpack-x64/`，包含 `AEiOU.exe`、`build.json`、`LICENSE` 和 `COPYRIGHT`，可以直接在本地运行和审计。清单记录提交、版本、编译周和 EXE 的 SHA-256。构建更新受管文件，保留同级 `data/`。旧 `.work/AEiOU-Unpack-x64/` 中已有的运行数据仍在原路径。Windows 10 22H2 主机预验收覆盖中文及空格路径、WebView2 加载、原生状态查询和随包数据目录。启动检查应在能运行 WebView2 的桌面会话执行。

Tauri 开发构建采用 A01，正式安装器与卸载器仍按下文验收。浏览器模拟入口见 [开发与测试](DEVELOPMENT.md)。 [Tauri 安装与构建前置条件](https://v2.tauri.app/start/prerequisites/)

## 私有预发行

从干净的 Git 提交构建并执行 `python -B -m scripts.package_release`。脚本核对 EXE 的四段版本、SHA-256 和提交，生成带许可证的 Unpack ZIP 与 `SHA256SUMS.txt`，输出到 `.work/release/`。私有 Release 标题与 tag 使用清单中的完整版本。GitHub 在同一 tag 提供对应源码，Windows、Apple 驱动和 WebView2 由设备环境提供。

运行开发包时，`data/backups/` 保存已验收的备份以及取消或中断后保留的 `.incomplete-*`。增量备份先复制基备份再由设备更新，因此磁盘需要容纳独立副本。当前备份检查覆盖非加密的状态元数据、SQLite 清单及数据文件的存在性。恢复、加密及外部备份目录待后续开发。

## Phase 0 可验证构建

`scripts/build_prototype.py` 生成 Windows 本地技术验证用的 Python 归档 `.work/AEiOU.pyz`。归档记录四段版本、UTC ISO 编译周、实际 UTC 时间、Git 提交、构建配置及源文件改动标记。可用 `python -B .work/AEiOU.pyz --version` 核对。

同一项目根目录的原型和桌面构建共用 `.work/prototype-builds.sqlite3`。`src-tauri/tauri.conf.json` 提供前三段版本；Cargo、Tauri、前端清单及锁文件预检一致后由账本分配第四段。本里程碑从 `0.2.0.001` 开始，第四段满 999 后增加 PATCH 并从 001 开始。参见 [版本记录](../CHANGELOG.md)。数据库串行分配构建号，允许失败留空。归档在暂存位置通过完整性与版本检查后替换旧归档。并发情况下只有更高的成功版本替换当前归档。账本记录各成功构建的元数据和 SHA-256，归档内版本为保留构建的版本下限。将当前账本随本地构建状态保留。

## 正式 Install 和开发 Unpack

Windows 首选在同一个 Tauri 编译产物上验证安装方式与开发解包方式。先评估 NSIS 每用户安装和受控卸载模板。验证正常安装、覆盖升级、卸载重试、无管理员日常运行及卸载选项的中英资源。安装默认目标为 `%LOCALAPPDATA%\Programs\AEiOU`，可由用户选择安全可写的路径。正式安装包采用前三段版本命名，内部元数据与同一编译产物保留完整版本。 [Tauri Windows 安装指南](https://v2.tauri.app/distribute/windows-installer/)

卸载范围由具体安装的受管清单决定。默认移除已安装程序和可重建缓存，保留持久应用数据。清除持久数据需要单独显式选择。无论采用哪种选项，备份、导入导出文件、恢复所需索引与密钥材料、共享 Apple 驱动及系统配对资料均应保留。活动任务、路径越界、reparse point、锁定文件和重试是验收重点。

开发 Unpack 与 Install 使用各自根目录。进一步验证 WebView2 数据目录、已有或离线运行时、失败构建保留上次产物及安装包复用版本。当前没有正式安装器或卸载程序。完整 Windows 构建还需核对 Rust、MSVC 与实际依赖。

## 发布素材

当前原型依赖本地 Python 标准库和 Windows SetupAPI。许可证全文来自 SPDX 许可证列表数据，源码使用 `GPL-3.0-or-later` 标识。正式分发前记录每个实际组件的版本、许可、来源和分发形态，为每个发布二进制准备对应源码以及构建和安装材料。 [SPDX 原文](https://github.com/spdx/license-list-data/blob/main/text/GPL-3.0-or-later.txt)

项目版权署名记录于 [COPYRIGHT](../COPYRIGHT)，并随应用关于页、Windows 版本资源和构建包提供。GPLv3 全文附录保留 GNU 的通用示例。 [GNU 许可证采用说明](https://www.gnu.org/licenses/gpl-howto.html)


### Windows 本机缓存与公开安装包

默认走 crates.io，无需安装本机代理。只有使用预置缓存或本机镜像时才将环境变量
`AEIOU_CARGO_CONFIG` 指向仓库外现有 Cargo 配置文件的绝对路径。Cargo 仍按锁文件
约束依赖，不能用本机镜像配置替换公开仓库默认配置。使用完整的离线缓存时可另设
`CARGO_NET_OFFLINE=true`。

Windows 公开构建前设 `AEIOU_RELEASE_REMAP=1`，由构建脚本为 Rust 与 MSVC C
分别遮蔽本地路径（C 的 `__FILE__` 来自 MSVC，单独设置 Rust 选项不会去除）。
该模式使用经验证的 MSVC 14.44；编译器不支持相应选项或最终 PE 仍发现个人路径时，
不得发布。安装包须在隔离目录实际安装、启动并卸载，核对提取载荷和对应源码哈希。
