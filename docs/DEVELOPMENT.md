# AEiOU 开发与测试

## 源码地图

| 目录 | 内容 |
| --- | --- |
| [frontend/](../frontend) | React 界面（`ui/`、`shell/`、`pages/`、`hooks/`、`styles/`）、语言与主题、浏览器和桌面入口、界面测试 |
| [src-tauri/](../src-tauri) | Windows 原生主程序、设备通信、受限 IPC 和资源配置 |
| [shared/frontend/](../shared/frontend) | TypeScript 契约与确定性模拟后端 |
| [prototype/](../prototype) | 独立的 Python 技术原型及 Windows SetupAPI 探针 |
| [tests/](../tests) | 跨入口回归测试 |
| [scripts/](../scripts) | 构建、版本计数与打包 |
| [art/icons/](../art/icons) | 已采用的 A01 和来源记录 |
| [docs/](./README.md) | 当前文档、独立研究和历史交接 |

项目本地的 `.work/` 保存产物、版本账本、依赖与测试暂存。开发包旁的 `data/` 属于本地运行数据。Git 跟踪源码、规范、锁文件和许可材料。

## 浏览器模拟与回归

在项目根目录运行。先用 Node 24 按锁文件准备前端依赖。

```powershell
npm.cmd --prefix frontend ci
npm.cmd --prefix frontend run dev
```

模拟入口支持空设备、待信任、多设备、断连、备份成功、失败和取消。用界面上方的模拟区切换场景和步进方式。桌面包的构建及运行见 [Windows 构建](BUILD.md)。

```powershell
npm.cmd --prefix frontend run typecheck
npm.cmd --prefix frontend test
node --test tests/frontend-mock.test.mjs
$env:PYTHONPATH = (Resolve-Path -LiteralPath prototype).Path
python -B -m unittest discover -s tests -v
```
