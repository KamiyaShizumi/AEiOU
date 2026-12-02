# AEiOU Phase 0 首轮记录

本页为 2026-12-01 的首轮证据。后续 Windows 桌面进度见 [构建与安装研究](BUILD.md)。

2026-12-01。当前成果是 Windows CLI 原型、初步模拟契约及上游研究。主机验证与设备验证分别记载。

## 环境与复现

| 项目 | 结果 |
| --- | --- |
| Windows | Windows 10 22H2 x64，Build 19045.6456 |
| 工具 | Python 3.13.3 AMD64、Git 2.52.0、Node.js 24.12.0。当前原型仅用 Python 标准库 |
| Apple 驱动和服务 | Apple Mobile Device Service 正在运行，服务文件版本为 560.60.2.13。DriverStore 内 `usbaapl64.inf` 记录 6.0.9999.69。待确认设备连接时实际绑定的驱动 |
| 独立仓库 | 按 1.1 版规范在共享 `main` 上开发。工作区登记仍沿用上级 `interactive.dev` |

构建及复现命令见 [README](../README.md)。

| 证据 | 结果 |
| --- | --- |
| 自动化测试 | 14 项通过，覆盖模拟事件、状态、功率数据、USB ID 匹配和解析、错误、句柄释放、入口路径及版本计数。测试只加载 Windows API 符号，设备枚举调用使用模拟数据 |
| Windows 原生绑定 | 从 Windows 系统目录加载 SetupAPI，核对调用符号和 AMD64 下 32 字节的设备信息结构 |
| 可移动归档 | `AEiOU.pyz` 通过 ZIP 完整性检查。复制到带中文和空格的目录并从其他工作目录启动，路径定位及三种备份模拟结果均正确。`layout` 未创建数据目录 |
| 模拟运行的网络检查 | Python 审计钩子阻断套接字及子进程调用，模拟命令仍通过。操作系统级出站阻断、抓包和文件/注册表审计待做 |
| 原型启动基线 | 重定位后的版本化归档运行 10 次 `simulate`，中位数 584.2 ms，含 Python 进程启动及 JSON 输出。该值用于记录原型测量条件 |
| 实际设备 | USB 枚举、信任、断连、诊断、备份与吞吐均待在明确授权设备上验证 |

## 架构与选型

原型将命令入口、类型化事件、模拟后端和 Windows SetupAPI 调用分开。Python 用于技术验证。正式工程按 1.1 版规范优先验证 Tauri 2 + Rust + React / TypeScript。后续在相同 Windows 10 主机上比较 libimobiledevice 和 Rust idevice，使用 pymobiledevice3 交叉核对协议行为。库版本、Apple 驱动、错误、CPU、内存、吞吐和许可作为选型证据。 [上游审计](../research/UPSTREAMS.md)

| 正式前端候选 | 初步依据与验证项 |
| --- | --- |
| Tauri 2 + Rust + React / TypeScript | Windows 开发依赖 WebView2 和 MSVC。验证固定运行时的体积、更新策略、可配置用户数据目录及离线行为。微软当前承诺 Windows 10 22H2 的 WebView2 更新至少到 2028 年 10 月，需按主机更新条件验证。 [Tauri 前置依赖](https://v2.tauri.app/start/prerequisites/) / [微软生命周期](https://learn.microsoft.com/en-us/DeployEdge/microsoft-edge-support-lifecycle) |
| Qt 6 / QML + Rust 或 C++ | Qt 6.12 文档列出 Windows 10 1809 及以上 x64，并说明该版本是最后支持 Windows 10 的 Qt 版本。验证指定分支的补丁维护、部署 DLL、启动体积、许可和 macOS 路径。 [Qt Windows 支持](https://doc.qt.io/qt-6/windows.html) |

本机查到 WebView2 151.0.4129.72 及 Visual Studio C++ 工具链所在安装版本 17.14.37906.3。未在 PATH 或默认安装位置查到 Rust 工具链。正式运行时待实际构建。后端使用进程内适配接口起步。工作进程、IPC、WebView 数据目录和后台任务的归属继续依据崩溃恢复与隔离验证决定。 [构建与安装研究](BUILD.md)

## 备份与恢复

Apple Devices 的本地备份、加密选项及恢复是官方对照。上游源码表明 MobileBackup2 实现使用 `Info.plist`、`Manifest.plist`、`Manifest.db` 和 `Status.plist`，部分工作目录还包含 SQLite 的 WAL/SHM。验证时分开记录协议结束、索引与载荷完整性和真实恢复。用合成夹具覆盖缺文件、损坏索引、错误密码和中途退出，再用获得授权的备份验证加密容器、格式变体与完整/增量对照。 [Apple Windows 备份与恢复说明](https://support.apple.com/guide/devices-windows/back-up-and-restore-your-device-mchla3c8ed03/windows) / [pymobiledevice3 源码](https://github.com/doronz88/pymobiledevice3/blob/8c397617c7fe0b70ca84c162a52a1e2e62ae751c/pymobiledevice3/services/mobilebackup2.py)

计划为每台设备使用互斥任务和同卷暂存目录，保留上一次验证通过的备份。隔离暂存文件与历史备份，验证暂存数据及索引后再更新本地发布记录。崩溃后依据保留的验证状态恢复或重新执行。Windows 的替换、刷盘、断电和双进程行为须通过故障注入验证。

通过 Apple Devices 和一个成熟上游建立对照。在同一设备、数据集、线材、连接速率、存储、加密状态和增量基线下记录阶段耗时、设备传输量、物理写入、CPU、峰值内存及重试。真实恢复留给单独获准的专用设备，本轮没有恢复实测。

## USB 和供电

当前 Windows 探针仅报告 PnP 候选设备。链路速度研究可从 USB hub 的连接信息接口开始，分别核对当前速率和设备最高能力。UCSI 的协商状态取决于控制器、固件和可访问接口。端口实测输出、设备实测输入、协商值和电池净功率各自需要明确来源。若软件缺少实测输入，继续评估可读数据的 USB 功率计，记录测量位置、采样、误差及线缆损耗。 [Windows SetupAPI](https://learn.microsoft.com/en-us/windows/desktop/api/setupapi/nf-setupapi-setupdigetclassdevsw) / [USB 链路查询](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/usbioctl/ni-usbioctl-ioctl_usb_get_node_connection_information_ex_v2) / [Windows UCSI](https://learn.microsoft.com/en-us/windows-hardware/drivers/usbcon/ucsi)
