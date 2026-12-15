<p align="center">
  <img src="art/icons/AEiOU.png" width="96" height="96" alt="AEiOU 图标">
</p>

<h1 align="center">AEiOU</h1>

<p align="center">
  <strong>简体中文</strong> / <a href="README.en.md" lang="en">English</a>
</p>

<p align="center">
  <strong>把 iPhone 或 iPad 备份到 Windows 电脑。</strong><br>
  通过 USB 连接设备，查看型号、系统版本和电量，回看历次备份。
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Windows-x64-0078D4?style=flat-square" alt="Windows x64">
  <img src="https://img.shields.io/badge/USB-iPhone_%7C_iPad-357763?style=flat-square" alt="USB: iPhone / iPad">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--or--later-4B5563?style=flat-square" alt="GPL-3.0-or-later"></a>
</p>

<p align="center">
  <a href="#第一次备份"><strong>第一次备份</strong></a> &nbsp;/&nbsp;
  <a href="#开发预览">开发预览</a> &nbsp;/&nbsp;
  <a href="#从源码构建">从源码构建</a> &nbsp;/&nbsp;
  <a href="https://github.com/KamiyaShizumi/AEiOU/releases">版本记录</a>
</p>

## 第一次备份

[Windows 预览版 0.0.0.013](https://github.com/KamiyaShizumi/AEiOU/releases/tag/0.0.0.013) 支持通过 USB 创建未加密的本地备份。电脑上需要 Apple 移动设备服务和 WebView2。

1. **连接设备。** 用 USB 数据线连接并解锁 iPhone 或 iPad。首次连接时，通过 Windows 上的「Apple 设备」或 iTunes 配对，在手机或平板上点 **信任**。
2. **选中设备。** 打开 AEiOU，点 **刷新设备**，在概览中核对型号和系统版本。
3. **开始完整备份。** 在备份页面选择 **完整备份**。进度和检查结果会显示在任务记录里。

同一台设备下次备份时，可以选 **增量备份**。AEiOU 会复制上次的备份，再把变化写入新副本。这样能保留两个时间点的备份，磁盘上需要容得下两份数据。

## 开发预览

[0.7.0.005 Windows x64 安装包](https://github.com/KamiyaShizumi/AEiOU/releases/tag/0.7.0.005)增加了备份日历浏览和 ICS 导出。加密与未加密的合成备份都已通过 Windows 日历导出测试；真实设备和备份仍待扩大验证。

| 用途 | 操作 |
| --- | --- |
| 浏览备份日历 | 按日期筛选事件，将一条或多条可导出的事件保存为 ICS 文件。 |
| 找回一段录音 | 按文件名搜索语音备忘录，试听后单独保存，或勾选多条导出 M4A 原件。 |
| 整理相册 | 打开相册预览照片，跨页选择要保留的原件，一次导出。 |
| 查找消息和联系人 | 浏览消息、附件和通话记录，按号码或邮箱搜索联系人，导出 vCard 或 CSV。 |
| 核对主屏幕 | 对照 Dock、主屏幕分页和文件夹布局，在已安装应用列表里查名称、版本和 Bundle ID。 |
| 检查 USB 连接 | 对照本次协商速率和设备支持的速率，查看系统识别出的端口类型。 |

查看加密备份时，用创建备份时的密码解锁。导出的原件以明文保存，建议选择受保护的目录。

## 从源码构建

在 Windows x64 上按[构建指南](docs/BUILD.md)准备 Python、Node.js 24、Rust MSVC、Visual Studio C++ Build Tools 和 WebView2。在仓库根目录运行：

```powershell
npm.cmd --prefix frontend ci
python -B -m scripts.build_desktop
```

启动构建目录中的 `AEiOU.exe`。想先看看界面，可以运行 `npm.cmd --prefix frontend run dev`，在浏览器里用模拟设备体验连接、断开和备份流程。

[文档索引](docs/README.md) / [开发与测试](docs/DEVELOPMENT.md) / [接口与原型](docs/API.md) / [产品规范](SPEC.md) / [应用图标](art/icons/README.md)

## 许可

Copyright (C) 2026 [KamiyaShizumi](https://github.com/KamiyaShizumi)。AEiOU 采用 [GNU GPL 第 3 版或任意后续版本](LICENSE)（`GPL-3.0-or-later`）。

[版权声明](COPYRIGHT)
