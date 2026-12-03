# AEiOU 前端交接

本页保留首轮交接。Codex 已于 2026-12-02 接管正式前端和后端。现行分工、构建和模拟入口见 [共享交接](../HANDOFF.md) 和 [开发与测试](../DEVELOPMENT.md)。

此交接支持 Antigravity 使用模拟后端开始 React / TypeScript 前端开发。首批场景为设备概览、信任状态、只读诊断和备份任务。打开 AEiOU 项目根目录后，先读 [AGENTS.md](../../AGENTS.md)、[INST.md](../../INST.md)、[SPEC.md](../../SPEC.md) 以及 [共享交接](../HANDOFF.md)。Google 官方文档支持从工作区加载 `AGENTS.md`。 [Antigravity 工作区规则](https://antigravity.google/docs/rules)

## 开发入口

- 正式前端代码由 Antigravity 在 `frontend/` 建立。双方按共享 `main` 和项目分工协作，共享类型变更先协调。
- 使用 [接口定义](../../shared/frontend/contract.ts) 的 `AeiouBackend` 和版本 `0.2.0`，从 [模拟后端](../../shared/frontend/mock.ts) 显式创建开发会话。默认场景包含一台已信任的平板和一台待信任的手机。
- 使用 [A01 PNG](../../art/icons/AEiOU.png) 作为已选品牌素材。Windows 打包使用 [AEiOU.ico](../../art/icons/AEiOU.ico)。关于页字段、双语、自有控件、键盘交互和无障碍要求见 [SPEC 第 9 节](../../SPEC.md)。
- 正式构建使用原生适配器。设备或后端不可用时呈现对应状态，保持实际设备数据与开发模拟数据可辨。界面按契约的能力和允许取消状态启用操作，原生后端负责权限和真实业务校验。 [Apple HIG 状态反馈](https://developer.apple.com/design/human-interface-guidelines/feedback)

## 接入和验证

从 React 的开发入口创建一次模拟会话，组件用 `useSyncExternalStore(backend.subscribe, backend.getSnapshot)` 订阅。同一状态下 `getSnapshot` 保持同一引用，界面收到更新后重新读取。卸载开发会话时调用 `dispose()`。 [React 外部状态订阅](https://react.dev/reference/react/useSyncExternalStore)

```ts
import { createMockBackend } from "../shared/frontend/mock.ts";

const session = createMockBackend({ scenario: "ready" });
const { backend } = session;
const snapshot = backend.getSnapshot();
```

| 验证内容 | 使用方式 |
| --- | --- |
| 无设备、待信任、多设备、已断开 | `scenario` 使用 `empty`、`trust_required`、`ready`、`disconnected` |
| 完整备份与确定进度 | 对 `sim-tablet` 调用 `startBackup({ deviceId: "sim-tablet", mode: "full" })` |
| 增量备份与未知进度 | 使用 `incremental`，`totalBytes` 为 `null` |
| 取消、错误、重连 | 根据 `canCancel` 调用 `cancelBackup(taskId)`，用 `setDeviceConnected("sim-tablet", false)` 模拟断开，再传 `true` 模拟重连 |
| 确定性测试 | 设置 `stepIntervalMs: null` 后调用 `advance()`，生产展示代码只依赖 `AeiouBackend` |

在项目根目录用 Node 24 运行以下命令。模拟后端无外部依赖或设备要求。

```powershell
node --test tests/frontend-mock.test.mjs
```

本轮在 Node 24 上通过 7 项模拟测试，TypeScript 7.0.2 严格类型检查通过。可用项目的 TypeScript 编译器重跑类型检查。

```powershell
tsc --noEmit --strict --module esnext --moduleResolution bundler --target es2022 --lib ES2022,DOM --allowImportingTsExtensions shared/frontend/contract.ts shared/frontend/mock.ts
```

运行时协议、Rust 命令和事件接入由 Codex 与 Antigravity 协调，前端通过同一个 `AeiouBackend` 接口更换实现。当前可基于模拟状态开发首批页面。Tauri 原生联调、真实设备与备份验收分别记录。 [Tauri 前后端调用](https://v2.tauri.app/develop/calling-rust/)
