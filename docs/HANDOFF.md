# AEiOU 共享交接

## 原生设备与私有仓库（2026-12-03）

- 维护者批准独立推进和私有 GitHub 发行。本轮采用 Windows 构建冒烟、合成 USB 服务和备份夹具。
- 正式前端修复底栏网格和默认系统主题，接入 USB 刷新、设备概览、原生诊断与本地备份历史。原生协议范围及限制见 [接口](API.md)。
- Python 原型独立到 `prototype/`，研究和历史交接归入文档子目录。 [开发与测试](DEVELOPMENT.md) / [文档索引](README.md)
- Windows 10 22H2 x64 通过 WebView2 IPC 启动检查与底栏布局检查。11 项界面用例、7 项模拟契约用例、14 项 Python 原型用例和 2 项 Rust 用例通过。本轮记录的是合成设备和备份夹具的结果。

## Codex 接管（2026-12-02）

- 用户确认 Antigravity 联审完成，授权 Codex 全权负责前后端及构建。后续 Antigravity 仅按用户指示处理少量重复性文本。联审前端保存在本地 `main` 的 `c1336bf`。
- 首轮修复标准开发入口的 StrictMode 会话释放、步进切换保留任务、备份进度文案和剪贴板错误反馈。保留 Antigravity 的首轮页面和 A01。
- Tauri 桌面入口使用本地 IPC 读取 Apple 移动设备服务及便携数据目录。设备连接和备份等待对应的原生实现与验收。浏览器模式可继续验证现有设备和备份流程。
- Windows 10 22H2 x64 主机完成 WebView2 加载和 IPC 往返。前端类型检查、10 项界面与桥接测试、7 项模拟契约测试及 14 项 Python 原型测试通过。设备协议、真机备份和正式安装器仍待对应阶段验收。
- 开发版本通过 [Windows 构建入口](BUILD.md) 迭代，成功产物保存到 `.work/AEiOU-Unpack-x64/`。离线依赖仍采用 AEiOU 的原缓存和源配置。

## Antigravity 正式前端基线（2026-12-01）

- 已在 `frontend/` 建立 React 19 + TypeScript + Vite 正式前端工程（`GPL-3.0-or-later`），严格对接 [前端契约](../shared/frontend/contract.ts)（`0.2.0`）与 [模拟后端](../shared/frontend/mock.ts)。
- 实现内容：
  - **视觉与离线合规**：采用基于 A01 玻璃环与钴蓝核心的浅色/深色双主题（`light` / `dark` / `system`），使用本地系统字体栈，不加载任何外部字体、CDN 或远端资源；完整打包 `LICENSE` 供离线查看。
  - **自有交互组件（SPEC §9.4）**：自定义 ARIA `Select`（无原生 `<select>`）、`SegmentedControl`、`Switch`、`Checkbox`、焦点管理 `Dialog` / `ConfirmDialog`、应用内 `DirectoryPickerDialog` 及 `ToastRegion`。
  - **核心视图**：`OverviewView`（空设备、待信任、已断开过期提示、多设备切换）、`DiagnosticsView`（严格区分端口输出、设备输入、USB PD 协商上限与电池净功率，保留 `0 W` 与 `unavailable`，含可筛选原始契约检查器与脱敏 JSON 复制）、`BackupsView`（5 阶段生命周期、确定/未知总量进度条、`committing` 阶段取消锁定、Typed Error 展示）、`SettingsView`（中英切换、主题切换、离线边界与便携存储/缓存清理演示）、`AboutView`（A01 图标、四段版本与 UTC ISO 编译周 `YYYY.WW`、可点击 `KamiyaShizumi` 链接、离线 GPLv3 全文弹窗、依赖声明与脱敏诊断复制）。
  - **开发模拟控制台**：仅在 `snapshot.source === "simulated"` 且传入 `simulation` 控制器时渲染，支持场景切换、自动/手动步进及模拟断连/重连。
- 本轮自迭代优化与验证（2026-12-01）：
  - 完成界面重构与文案去防御性优化：消除中文界面残留英文、补充禁用备份原因说明、增加 `Dialog` Tab 焦点环绕与 `DirectoryPickerDialog` 上级返回/键盘导航、升级四平面供电矩阵与 5 列无横向溢出检查器、连接式 5 阶段备份步进器、分段存储占比条及内联主题首帧防闪烁脚本；并将全套中英文文案调整为平实、以用户操作为中心的桌面端表达（保留全部数据准确性与脱敏导出逻辑）。
  - `frontend/` 下 `npm.cmd run typecheck` 通过（0 错误）。
  - `frontend/` 下 `npm.cmd test`（Vitest）6 项前端集成测试全部通过。
  - `frontend/` 下 `npm.cmd run build` 生产构建成功（`frontend/dist/`，已忽略于 `.gitignore`）。
  - 仓库根目录 `node --test tests/frontend-mock.test.mjs` 7 项模拟契约测试全部通过。
  - 本地 `vite preview`（`127.0.0.1:4173`）完成 `1280×840`（zh-CN 浅色）与 `1024×700`（EN 深色）视觉、布局与文案语气复验。
- 待 Codex / 后续联调：实现 `AeiouBackend` 的 Tauri / Rust 原生适配器并替换 `main.tsx` 中的模拟入口；正式版本号与安装/卸载器集成随原生构建接入。

## A01 定稿与前端交接

- 用户选定 A01 玻璃环。[正式 PNG 和 Windows ICO](../art/icons/README.md) 已通过透明通道、尺寸与 Win32 加载检查。
- [首轮前端交接](history/ANTIGRAVITY.md) 记录设备概览、信任状态、诊断和备份流程的模拟入口。前端契约为 `0.2.0`，Python CLI 原型接口保持 `0.1.0`。
- [模拟测试](../tests/frontend-mock.test.mjs) 覆盖设备快照、事件订阅、备份进度、取消、失败与重连。当前共享分支为 `main`。Tauri / Rust 适配器和真机联调待验证。

## 2026-12-01 首轮原型

- 项目名称固定为 `AEiOU`，第三个字母 `i` 小写。名称规则写入 `README.md` 和 `AGENTS.md`。
- 按 `INST.md`、`SPEC.md` 1.1 版采用共享 `main`。原型从旧规则下的试验工作区迁回项目根目录，保留用户正在编辑的两份规范。原型构建输出位于 `.work/AEiOU.pyz`。
- [原型接口](API.md) 使用契约版本 `0.1.0`。设备和任务事件可离线生成；Windows USB 入口使用独立数据来源标记。
- [测试及研究状态](research/PHASE-0.md) 包含首轮测试和可移动归档验证。[构建与安装研究](BUILD.md) 记录版本构建、GPL 许可及安装/卸载方案。真机、Windows 11、系统级网络隔离及正式技术栈仍待验证。
- [图标候选记录](../art/icons/phase-0/README.md) 保存三组共九张独立 ImageGen 原图、编号预览、实际尺寸对照和真实生成记录。
- Antigravity 可将此工作区作为项目打开。Google 官方文档列明其工作区支持自动读取 `AGENTS.md`，其中已链接到两份规范。本轮依据官方格式核对，实际客户端加载仍待在 Antigravity 中验证。 [Google Antigravity 项目规则](https://antigravity.google/docs/rules-workflows/)
- 下一轮先验证候选通信库的 Windows 构建，完善合成备份夹具和故障注入。真机验证需要用户明确指定设备和允许的只读或备份操作。优先取得 Lightning 与 USB-C 的连接和诊断证据，再建立备份对照。
