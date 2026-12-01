# AEiOU 共享交接

## A01 定稿与前端交接

- 用户选定 A01 玻璃环。[正式 PNG 和 Windows ICO](../art/icons/README.md) 已通过透明通道、尺寸与 Win32 加载检查。
- Antigravity 可以通过 [前端交接](ANTIGRAVITY.md) 使用模拟后端开发设备概览、信任状态、诊断和备份流程。前端契约为 `0.2.0`，Python CLI 原型接口保持 `0.1.0`。
- [模拟测试](../tests/frontend-mock.test.mjs) 覆盖设备快照、事件订阅、备份进度、取消、失败与重连。当前共享分支为 `main`。Tauri / Rust 适配器和真机联调待验证。

## 2026-12-01 首轮原型

- 项目名称固定为 `AEiOU`，第三个字母 `i` 小写。名称规则写入 `README.md` 和 `AGENTS.md`。
- 按 `INST.md`、`SPEC.md` 1.1 版采用共享 `main`。原型从旧规则下的试验工作区迁回项目根目录，保留用户正在编辑的两份规范。原型构建输出位于 `.work/AEiOU.pyz`。
- [原型接口](API.md) 使用契约版本 `0.1.0`。设备和任务事件可离线生成；Windows USB 入口使用独立数据来源标记。
- [测试及研究状态](PHASE-0.md) 包含首轮测试和可移动归档验证。[构建与安装研究](BUILD.md) 记录版本构建、GPL 许可及安装/卸载方案。真机、Windows 11、系统级网络隔离及正式技术栈仍待验证。
- [图标候选记录](../art/icons/phase-0/README.md) 保存三组共九张独立 ImageGen 原图、编号预览、实际尺寸对照和真实生成记录。
- Antigravity 可将此工作区作为项目打开。Google 官方文档列明其工作区支持自动读取 `AGENTS.md`，其中已链接到两份规范。本轮依据官方格式核对，实际客户端加载仍待在 Antigravity 中验证。 [Google Antigravity 项目规则](https://antigravity.google/docs/rules-workflows/)
- 下一轮先验证候选通信库的 Windows 构建，完善合成备份夹具和故障注入。真机验证需要用户明确指定设备和允许的只读或备份操作。优先取得 Lightning 与 USB-C 的连接和诊断证据，再建立备份对照。
