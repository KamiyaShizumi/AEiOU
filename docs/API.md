# AEiOU Phase 0 原型接口

## 前端接口 0.3.0

[TypeScript 契约](../shared/frontend/contract.ts) 用于前端，包含设备、诊断、备份任务和类型化错误。[开发入口](DEVELOPMENT.md) 包含模拟接入与测试，下文记录 CLI 原型格式。

- `getSnapshot()` 返回只读快照。订阅回调通知数据已变更，调用方重新读取快照并在卸载时退订。设备 ID 和任务 ID 按不透明字符串使用。
- `startBackup` 返回是否受理和对应任务，最终结果以快照中的任务状态为准。只有 `completed` 表示验证后的成功。`canCancel` 表示当前能否提交取消请求。
- `totalBytes: null` 表示总量未知。诊断的 `unavailable` 值为 `null`，`stale` 为保留的上次读数。`available` 的 `0` 是有效测量值。USB 端口输出、设备输入、PD 协商上限及电池净功率独立呈现。
- `source: "simulated"` 表示本地开发数据。`source: "native"` 来自桌面后端。命令失败以 `BackendErrorCode` 返回，文案由界面按语言呈现。

## Tauri 桌面入口

桌面构建按 `desktop` 模式打包。`desktop_status` 读取 Windows Apple 移动设备服务状态、WebView2 版本和 EXE 同级的数据目录。`desktop_snapshot` 返回 USB 扫描状态、设备和备份任务。设备编号在一次应用运行中保持稳定，诊断和状态 IPC 只使用该编号。Pair Record、UDID 和证书留在后端。设备探测仅将服务所有的本机 USB 通信端口作为目标，使用现有设备信任记录。

`begin_backup` 只接收本次运行的设备编号和 `full` 或 `incremental`；`cancel_backup` 接收对应任务 UUID。后端重新识别设备和信任会话，检查加密状态和增量基备份。非加密备份通过 MobileBackup2 写入独立目录，校验设备标识、完成状态、SQLite 清单和数据文件后发布到本地备份历史。设备收到的数据量按会话实际字节统计，包含协议开销，总量和传输速率当前留空。

原生命令仅对主窗口授权。用户点击开发者链接时可调用 `open_developer_profile` 打开固定地址。构建检查使用 `--smoke-test`，用隔离快照验收 IPC 和底栏布局。浏览器入口使用模拟契约。 [Tauri 命令与参数](https://v2.tauri.app/develop/calling-rust/)

## CLI 原型 0.1.0

契约版本为 `0.1.0`。CLI 成功时在标准输出返回一个 JSON 对象，包含 `product`（固定为 `AEiOU`）、`contract_version` 和 `source`。数据结构在 [contract.py](../prototype/aeiou/contract.py) 定义。

| 命令 | `source` | 结果 |
| --- | --- | --- |
| `simulate --backup-result completed` | `simulated` | `device_events`、`backup_events`。`--backup-result` 也接受 `failed` 和 `cancelled` |
| `host` | `local_host` | 主机系统、Windows Build、架构和 Python 版本 |
| `layout` | `local_layout` | 从入口解析的 `app_directory` 和拟用的 `data_directory`，此命令只报告路径 |
| `windows-usb --product-id <四位十六进制 PID>` | `windows_setupapi` | 规范化的 `product_id` 和匹配的 `apple_usb_candidate_count` |

模拟设备事件包含 `sequence`、`kind`、`device_id` 和 `device`。断开时 `device` 为 `null`。其余事件的设备快照包含 `trust`、`model`、`os_version` 和 `measurements`。设备或系统版本不可用时为 `null`。信任状态为 `unknown`、`trust_required` 或 `trusted`。

每个诊断项含 `kind`、`status`、`value`。明确区分 USB 端口实际输出、设备实际输入、USB PD 协商上限、电池净功率、电量和链路速率。单位编码在 `kind`，例如 `usb_device_input_power_w`。不可用值为 `null`，有效的零值为数值 `0`。当前快照的全部诊断项都是合成数据。

备份事件包含 `sequence`、`task_id`、`device_id`、`state`、`bytes_transferred` 和可空的 `error`。成功序列是 `preparing` → `transferring` → `committing` → `verifying` → `completed`。失败和取消是独立终态。两个事件集合分别排序，序号从 1 开始。模拟输出为一次性样本，后续 IPC 的订阅、取消请求及能力检测接口待验证。

USB 命令依赖 Windows SetupAPI，依据 Apple VID 和指定 PID 统计当前 USB 枚举中的设备节点，排除独立的复合设备接口条目。计数可以包含匹配同一 PID 的多个节点。Windows PnP 只能提供此处的枚举证据，设备类型、信任、附加诊断和连接速率仍需各自的数据来源。API 失败时退出码为 1，标准错误返回 `error.code` 和可用的 `error.winerror`，标准输出无部分结果。参数错误由命令行解析器报告，退出码为 2。
