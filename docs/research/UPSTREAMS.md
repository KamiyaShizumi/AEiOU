# AEiOU Phase 0 上游初审

使用公开仓库的固定提交。证据来自源码、构建清单及上游说明。表中平台声明有待本机复测。当前原型仅使用 Python 标准库和系统 SetupAPI。

| 项目 | 证据与适用范围 |
| --- | --- |
| iDescriptor | 提交 `572a4b192be1ff59276ad0b7b08aafad2efb5643`。Rust + Qt，入口声明备份管理模块，清单含 Windows 服务和凭据依赖，许可证声明 AGPL-3.0-or-later。用于比较跨平台架构与部署。 [入口](https://github.com/iDescriptor/iDescriptor/blob/572a4b192be1ff59276ad0b7b08aafad2efb5643/src/main.rs) / [构建清单](https://github.com/iDescriptor/iDescriptor/blob/572a4b192be1ff59276ad0b7b08aafad2efb5643/Cargo.toml) |
| Phosphor | 提交 `a01d7fc87891447c2c32ee37fb9e5a94b6a4f6b5`。Swift 清单要求 macOS 14，MIT。说明文档列出 `Manifest.db` 浏览、加密备份及提取能力，可用作备份查看器研究。解析源码待核查。 [备份说明](https://github.com/momenbasel/Phosphor/blob/a01d7fc87891447c2c32ee37fb9e5a94b6a4f6b5/README.md) / [平台清单](https://github.com/momenbasel/Phosphor/blob/a01d7fc87891447c2c32ee37fb9e5a94b6a4f6b5/Package.swift) / [许可](https://github.com/momenbasel/Phosphor/blob/a01d7fc87891447c2c32ee37fb9e5a94b6a4f6b5/LICENSE) |
| iPhone Manager | 提交 `82eedce4a9b2b58de731bd295506929d2a8342c3`。GPL v3。Python 正常连接使用 pymobiledevice3，发现层支持 USB 与 Wi-Fi，连接代码使用带配对等待的工厂。高级模式含外部设备目录请求，用于了解依赖和出站审计重点。 [发现源码](https://github.com/tmkaio/iphone-manager/blob/82eedce4a9b2b58de731bd295506929d2a8342c3/app/device.py) / [模式源码](https://github.com/tmkaio/iphone-manager/blob/82eedce4a9b2b58de731bd295506929d2a8342c3/app/modes.py) / [许可](https://github.com/tmkaio/iphone-manager/blob/82eedce4a9b2b58de731bd295506929d2a8342c3/LICENSE) |
| libimobiledevice | 提交 `a7c6a134fec64be56bf689032d0487f728e22d84`。所审 Lockdown 和备份工具文件声明 LGPL-2.1-or-later。握手代码在部分分支执行配对，因此只读测试需明确选择不会自动配对的调用路径。备份工具是 MobileBackup2、流式传输和恢复流程的优先对照。 [Lockdown 源码](https://github.com/libimobiledevice/libimobiledevice/blob/a7c6a134fec64be56bf689032d0487f728e22d84/src/lockdown.c#L708-L780) / [备份工具](https://github.com/libimobiledevice/libimobiledevice/blob/a7c6a134fec64be56bf689032d0487f728e22d84/tools/idevicebackup2.c) |
| pymobiledevice3 | 提交 `8c397617c7fe0b70ca84c162a52a1e2e62ae751c`。GPL-3.0-or-later。源码提供 MobileBackup2、完整与增量条件、Diagnostics Relay、MobileGestalt 和电池数据解析，可用作独立协议及字段交叉验证。 [备份源码](https://github.com/doronz88/pymobiledevice3/blob/8c397617c7fe0b70ca84c162a52a1e2e62ae751c/pymobiledevice3/services/mobilebackup2.py) / [诊断源码](https://github.com/doronz88/pymobiledevice3/blob/8c397617c7fe0b70ca84c162a52a1e2e62ae751c/pymobiledevice3/services/diagnostics.py) / [构建清单](https://github.com/doronz88/pymobiledevice3/blob/8c397617c7fe0b70ca84c162a52a1e2e62ae751c/pyproject.toml) |
| idevice | 提交 `c8fff6d7fb2690eaeb591ce510754effa7b1e19b`。核心 crate 清单标注 MIT。Rust 源码包含 usbmuxd、MobileBackup2、备份回调和进度快照，适合与 C 实现比较。Windows 设备连接以及完整和增量备份待验证。 [核心 crate 清单](https://github.com/jkcoxson/idevice/blob/c8fff6d7fb2690eaeb591ce510754effa7b1e19b/idevice/Cargo.toml) / [usbmuxd](https://github.com/jkcoxson/idevice/blob/c8fff6d7fb2690eaeb591ce510754effa7b1e19b/idevice/src/usbmuxd/mod.rs) / [备份源码](https://github.com/jkcoxson/idevice/blob/c8fff6d7fb2690eaeb591ce510754effa7b1e19b/idevice/src/services/mobilebackup2.rs) |
| idevicerestore | 提交 `ed14f0693d80947f539c2a7597999fb90ee1dcf9`。用途为 IPSW 固件恢复，留作后续阶段的资料。根许可证是 LGPL v3，所查入口文件的许可声明为 LGPL v2.1 或之后版本，进一步使用前需按实际文件复核。 [根许可](https://github.com/libimobiledevice/idevicerestore/blob/ed14f0693d80947f539c2a7597999fb90ee1dcf9/COPYING) / [固件恢复入口](https://github.com/libimobiledevice/idevicerestore/blob/ed14f0693d80947f539c2a7597999fb90ee1dcf9/src/idevicerestore.c) |

Windows 试验的优先路径是复用已安装的 Apple 服务，用两个候选实测发现、已有授权的读取、会话冲突和断开重连。进一步集成前固定具体发布版本或 commit，核查 libusbmuxd、libplist、加密库及包装层的传递依赖和许可，并验证最小 Windows 版本。全量源码与许可证审计、实际构建和部署测试仍待执行。

## 原生预发行采用的组件

- `ios-core 0.1.18`（MIT 或 Apache-2.0，提交 `7f26b7247229dc49a405d97aa7189837b5d81128`）用于解析现有 Pair Record、MobileBackup2、AFC 同步锁和设备通知。AEiOU 自行限定 usbmux 连接地址、设备传输类型及已配对证书，采用 rustls 验证 TLS 签名。 [上游代码](https://github.com/oslo254804746/rust-ios-device/tree/7f26b7247229dc49a405d97aa7189837b5d81128)
- `plist 1.10.5`（MIT）解析属性表，`rusqlite 0.43.0`（MIT，底层 SQLite 属于公有领域）以只读方式检查备份清单。版本及校验值见 [Cargo.lock](../../src-tauri/Cargo.lock)，发行包内附依赖许可文件。
