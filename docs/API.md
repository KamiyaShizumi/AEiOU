# AEiOU Phase 0 原型接口

契约版本为 `0.1.0`。CLI 成功时在标准输出返回一个 JSON 对象，包含 `product`（固定为 `AEiOU`）、`contract_version` 和 `source`。数据结构在 [contract.py](../src/aeiou/contract.py) 定义。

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
