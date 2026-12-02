# AEiOU 首轮前端复验

本页保留 Antigravity 基线的复验结果。Codex 接管后修复了开发入口会话释放和备份分隔符问题。当前验证见 [共享交接](HANDOFF.md)。

2026-12-02，Codex 复验 Antigravity 的首轮前端。复验对象为本地 `main` 的 `ad86a24` 加未跟踪的 `frontend/` 目录及其锁文件，共 34 个前端输入。源码快照摘要按相对路径排序，对每个文件依次写入 UTF-8 路径、一个零字节和文件 SHA-256 原始字节，再计算整体 SHA-256。结果为 `8efaa14e45c7af026fd9fba4a2d455e7dc48fa32dd6fe272efa27b245090160c`。 [Antigravity 首轮交接](HANDOFF.md)

| 检查 | 实际结果 |
| --- | --- |
| `frontend/` 下 `npm.cmd test` | 6 项通过，含双语、备份取消、断连和诊断状态 |
| `frontend/` 下 `npm.cmd run build -- --outDir ../.work/frontend-recheck/dist` | TypeScript 类型检查和 Vite 构建通过，使用 Node 24.12.0、npm 11.6.2、Vite 6.4.6 |
| 项目根目录下 `node --test tests/frontend-mock.test.mjs` | 7 项通过 |
| 项目根目录下 `python -B -m unittest discover -s tests`，`PYTHONPATH=src` | 14 项通过 |
| A01 资源校验 | 打包后的 PNG 与已选母版字节相同，SHA-256 为 `5bdf0792067290f940df4566ffa8cc53eb398ccb978c2a48e021d96b69383392` |

## 开发入口的问题

- 从实际 `main.tsx` 挂载 React 开发入口后，默认的已信任设备显示正常。点击“开始完整备份”返回 `backend_unavailable`，任务列表为空。将模拟步进切换为手动后重试，能启动任务。复现使用 Vitest 和 jsdom。复现配置位于项目内 `.work/frontend-recheck/vite.config.mts`，可在根目录执行 `node frontend/node_modules/vitest/vitest.mjs run --config .work/frontend-recheck/vite.config.mts`。该复现用例断言了目前的异常和切换后的行为。 [开发入口](../frontend/src/main.tsx#L17) / [React StrictMode 生命周期](https://react.dev/reference/react/StrictMode#fixing-bugs-found-by-re-running-effects-in-development)
- `StrictMode` 的开发期额外清理调用了 `session.dispose()`，随后界面仍使用同一会话。现有 6 项用例直接挂载 `App` 并传入已创建的会话，未覆盖该入口。入口修复后应从默认场景直接启动完整备份，并复测切换场景及退出后的会话清理。 [现有界面测试](../frontend/src/__tests__/App.test.tsx#L10)
- 备份进度仍有四处可见文案使用 `U+00B7`，涉及中英文的未知总量文案及概览、备份两个视图。相关测试断言也应随文案更新。 [中英文文案](../frontend/src/i18n/messages.ts#L421) / [备份视图](../frontend/src/views/BackupsView.tsx#L273) / [概览视图](../frontend/src/views/OverviewView.tsx#L254)

首轮 Vite 构建使用模拟接口 `0.2.0`。原生 IPC、真机设备和备份、Windows 安装器及统一构建编号仍待联调。前端源码及共享交接文件仍是 Antigravity 的工作区改动。
