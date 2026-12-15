# AEiOU

AEiOU 是采用 GPL-3.0-or-later 的开源 iOS 和 iPadOS 设备管理桌面应用项目。核心目标是可靠、快速的本地备份与恢复，以及有明确数据来源的设备诊断。应用默认离线。开发构建采用便携方式，正式 Windows 二进制采用带专用卸载入口的安装包。

正式名称为 **AEiOU**，第三个字母 `i` 小写。

## 从这里开始

| 文件 | 用途 |
| --- | --- |
| [INST.md](INST.md) | Phase 0 启动指令、职责分工和当前授权范围 |
| [SPEC.md](SPEC.md) | 产品与工程规范、平台要求、安全要求和验收标准 |
| [AGENTS.md](AGENTS.md) | 在本目录继续工作的协作入口 |
| [开发与测试](docs/DEVELOPMENT.md) | 源码导航、浏览器模拟和回归命令 |
| [文档索引](docs/README.md) | 接口、构建、研究与历史 |

## 当前状态

桌面工程使用 Tauri 2、Rust、React 和 TypeScript。独立的 Python CLI 保存在 `prototype/`。版本和开发包见 [私有仓库 Releases](https://github.com/KamiyaShizumi/AEiOU/releases)。 [共享交接](docs/HANDOFF.md)

## 构建和运行

在 Windows 10 或 11 x64 的项目根目录，从已安装 Node 和锁定的前端依赖启动构建。原生构建使用 Rust/Cargo MSVC 工具链、Visual Studio C++ Build Tools 和 WebView2 Runtime。

```powershell
python -B -m scripts.build_desktop
```

本地审计可直接运行 `build/AEiOU-Unpack-x64/AEiOU.exe`。同目录保留构建清单和许可证。设备发现使用已安装的 Apple Mobile Device Service。建立设备信任后，概要显示读到的整机序列号，详情列出设备返回的部件信息及来源。保修到期日以 Apple 的设备设置或官方网站为准。备份管理支持预览版的非加密完整备份、基于同设备历史的增量备份和本地历史。 [使用与构建](docs/BUILD.md) / [接口](docs/API.md)

### Python 技术原型

在本目录的 PowerShell 中执行。原型使用 Python 3.11 或以上提供的标准库。本轮实测环境为 Windows 10 22H2 x64 和 Python 3.13.3。

```powershell
python -B scripts/build_prototype.py
python -B .work/AEiOU.pyz --version
python -B .work/AEiOU.pyz host
python -B .work/AEiOU.pyz layout
python -B .work/AEiOU.pyz simulate
python -B .work/AEiOU.pyz simulate --backup-result failed
python -B .work/AEiOU.pyz simulate --backup-result cancelled
$env:PYTHONPATH = (Resolve-Path -LiteralPath prototype).Path
python -B -m unittest discover -s tests -v
```

模拟命令返回合成 JSON 事件。真实 USB 发现获得授权后，可以使用 `windows-usb --product-id` 并传入四位十六进制 Product ID。该命令统计 Windows PnP 中匹配的 Apple USB 候选。 [原型接口](docs/API.md)

## Phase 0 范围

- 以 Windows 10 22H2 x86-64 为首要实测基准，核查 Windows 11 x86-64 兼容性。macOS 支持留待后续阶段。
- 检查协作与开发环境，审计参考项目和依赖，比较候选技术栈，再验证 Windows 上的设备发现、信任状态、只读诊断、断开重连和离线运行。
- 研究完整、增量和加密备份的格式、完整性与性能，以及恢复条件。USB 供电诊断分别验证实测功率、USB PD 协商值和电池净功率。
- 验证便携部署、安全边界与网络限制，维护接口契约、模拟后端和正式前端。
- 真实设备测试须先明确授权的设备与操作。Phase 0 的执行顺序和交付清单见 [SPEC.md 第 14 节](SPEC.md)。

## 许可证

Copyright (C) 2026 KamiyaShizumi。AEiOU 以 GNU 通用公共许可证第 3 版或任何后续版本授权。第三方组件沿用各自的版权和许可。 [项目署名](COPYRIGHT) / [许可证全文](LICENSE) / [开发者主页](https://github.com/KamiyaShizumi)

[共享交接](docs/HANDOFF.md) / [上游审计](docs/research/UPSTREAMS.md) / [构建与安装研究](docs/BUILD.md) / [正式图标](art/icons/README.md)
