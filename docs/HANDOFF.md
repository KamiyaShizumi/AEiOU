# AEiOU 共享交接

## 备份日历

- 0.7.0.004 从 0.6.0.001 接续。打开未加密备份或用原密码解锁加密备份后，进入「备份日历」。可按日历和日期浏览，单项或勾选最多 500 项另存 ICS。
- 全天用排他的结束日期。带已知时区的单次事件用 UTC 保留精确时刻，源时区名称另存。仅导出可确定规则的 UTC 或全天日常、每周重复。浮动时间、规则复杂或单次改期的系列会标明原因。
- 复用只读数据库读取、目录校验与无覆盖提交。独立产物和合成验收位于 `build/audit/AEiOU-calendar/`。

## 备份语音备忘录

- 0.6.0.001 接续 0.5.1.002。从「备份」打开未加密备份，或用原密码打开加密备份，选择「语音备忘录」。按备份清单中的录音文件名显示，支持搜索、试听、单项和批量导出。
- 试听在当前会话内用内存提供 M4A，单件上限 16 MiB。导出复用流式原件读取、已有文件跳过和完整性验证，保留数据域和原相对目录。
- 展开包和合成验收位于 `build/audit/AEiOU-voice-memos/`。真实 iPhone 备份的路径、格式和编码覆盖待核对。

## USB 连接诊断（2026-12-15）

- 0.5.1.002 接续 0.5.0.001，沿用「供电与诊断 → 检查 USB 连接」。在同一区域确认连接状态、本次协商速率、设备报告的速率级别、集线器端口协议和类型。
- 端口类型仅在 Windows 集线器明确报告 USB-C 时显示。没有可确认标志时标为无法识别。设备速率能力来自独立的能力位，具体最高速率、线材型号、真伪和供电能力均无硬件证据。
- Windows 合成验收、展开包和源码位于 `build/audit/AEiOU-usb-diagnostics/`。具体机型、Windows 驱动和扩展坞组合待用授权硬件验收。

## iPhone 主屏幕布局（2026-12-15）

- 0.5.0.001 接续 0.4.0.002，入口为「已安装应用 → 读取主屏幕布局」。按设备服务返回的顺序显示 Dock、主屏幕、文件夹子页和空槽。已安装应用列表可独立读取与搜索。
- 通过既有 USB 信任会话读取 SpringBoard 布局，匹配可用的用户应用名称、版本和 Bundle ID。服务拒绝、不可用、设备锁定、断连及等待信任分别反馈。设备提供的实际坐标及系统应用版本可能缺失。
- Windows 合成验收、源码、补丁与展开包位于本地 `build/audit/AEiOU-home-screen/`。真实 iPhone 的服务可用性及布局保真度仍待授权验收。

## 本地备份相册分页（2026-12-15）

- 0.4.0.002 从 0.3.0.002 接续。两种备份共用相册和成员的 50 项分页，包含由可见照片和视频生成的「所有照片和视频」及 Photos.sqlite 中的普通相册。
- 支持任意成员页的在地预览、跨页勾选和分文件原件导出。同名批次采用稳定序号并保留既有目标。设备相册、全库原件和通讯录沿用基线。
- Windows 合成验收、源码及展开包位于本地 build/audit/AEiOU-albums-complete/。HEIC 实际取决于 Windows 可用解码器，原件导出不依赖解码。

## 本地备份通讯录（2026-12-15）

- 隔离候选 0.3.0.002 接续 0.2.0.001。加密和未加密通讯录共用每页 50 人的界面，按姓名、组织、所有可读电话或邮箱搜索。跨页勾选和当前全部匹配项均可导出。
- 原生 vCard／CSV 保存沿用备份导出暂存保护、完整性复读和已有文件保护。CSV 以单元格内换行保留多值。
- 原件、短信、通话及相册沿用候选基线。本轮相册目录分页未纳入改动。独立 Windows 构建和验收位于 build/audit/AEiOU-contacts-complete/。

## 0.2.0 本地备份资料库里程碑

- 仅在独立候选整理版本，沿用 .063 的短信附件扩展与此前的备份工作流。版本来源、历史映射及构建口径见 [版本记录](../CHANGELOG.md)。
- 旧 Git 标签和发布包不变。候选源码没有独立 Git 提交，清单标记 unavailable / source_modified；正式预发行仍须从干净的、对应的 Git 提交重新构建。



## Windows 备份导出强制退出清理（2026-12-14）

- 隔离候选 `0.0.0.063` 从 `.062` 接续。Windows 备份原件共用由系统关闭文件句柄时自动删除的暂存文件。校验通过后在同一句柄上无覆盖改名，随后解除自动删除。
- 采用 Antigravity 的合成夹具，Windows 10 22H2 NTFS 实测两类备份分别写入大文件时正常取消和强制终止。进程退出即清除暂存，重启未选目标及重试后仍无新增暂存。保留先前完成的原件和用户自己保存的同名前缀文件。
- 产物、基线位置和未验证范围位于本地 `build/audit/AEiOU-backup-crash-safe/`。真实备份、物理断电、目标卷拔出及其他文件系统待另行验证。旧格式及功能扩展继续列为待办。

## 本地备份全库查找、预览和原件导出（2026-12-14）

- 从 `.057` 启动独立候选 `0.0.0.062`。两种本地备份共用全库查找、精确计数、跨页勾选、基础预览和四种导出范围。加密继续使用原密码和现代只读格式。
- 覆盖受支持的普通原件，包括其他分类。加密相册、通讯录、短信、通话记录和线材身份独立待办。源目录始终只读，导出保留数据域和相对路径。已有目标可安全跳过。
- Antigravity 复核清单、补测建议和本地证据位于 `build/audit/AEiOU-backup-library/`。 [覆盖矩阵](research/WORKFLOW-COVERAGE.md)

## 本地备份分类筛选和批量另存（2026-12-13）

- 从 `.055` 接续，独立候选 `0.0.0.057`。「备份历史」的本地未加密和加密入口共用分类、清单搜索、多选和逐项保存结果。
- 批次最多 20 项，范围为可验证的文档与相机原件。其余条目仍可浏览清单，加密分类数据库、整类及全量导出保留待办。
- 展开包、合成夹具验收、累计补丁和恢复信息位于本地 `build/audit/AEiOU-backup-batch/`。USB 链路和线材身份分别记录。 [覆盖矩阵](research/WORKFLOW-COVERAGE.md)

## 加密 iPhone 备份清单与单个原件另存（2026-12-13）

- Windows 独立候选 `0.0.0.055` 从 `.054` 接续。「备份历史 → 打开加密备份」使用用户原密码，本机只读查看受支持的加密清单并另存一个通过摘要校验的原件。
- 首版限定现代双阶段 KeyBag、加密 SQLite 清单及部分普通文件，通讯录、通话记录、两类备份的统一浏览与全面导出保持分期。真实备份的格式覆盖待授权实测。
- 实际 Windows 桌面使用独立生成的加密合成夹具，验密码、取消、损坏、同名、锁定及源哈希。产物、复现和证据位于 `build/audit/AEiOU-encrypted-backup/`。 [覆盖矩阵](research/WORKFLOW-COVERAGE.md)

## 备份备忘录、相册原件导出与诊断报告（2026-12-13）

- Windows 独立候选 `0.0.0.054`，从 `.053` 接续。新增备份备忘录索引、备份相册成组选取并导出原件、保存本地脱敏诊断 TXT。
- 通话记录接续到原密码只读解锁后。备忘录暂限受支持格式的标题、文件夹及摘要。独立保护条目隐藏标题、文件夹和摘要。两类本地备份的全范围查看与导出继续列为后续。
- Windows 实际桌面以合成备份和合成 USB 证据验收。展开包与验收见本地 `build/audit/AEiOU-notes-album-report/`。 [工作流矩阵](research/WORKFLOW-COVERAGE.md)

## 本地 iPhone 备份查看与导出（待做）

- 范围包括未加密备份及由所有者输入原密码后在本机只读打开的加密备份。目标是查看和导出备份实际包含且正常可读的全部数据。加密首期验收文件清单、通讯录、密码错误、损坏、格式不支持和关闭后的会话清除。
- 两类备份统一清单、搜索和原件查看，支持按文件、分类或整份备份导出到用户选择的新目标，提示明文隐私风险。分类逐步补可读界面和常用格式，未知格式以原件导出为兜底。缺失、损坏和独立保护分别标示。
- 验收使用合成备份。密码不保存、不记入日志，关闭后清除会话材料，源备份不修改、不覆盖、不上传。恢复、改写、真机以及真实个人备份不属于该待办的初期验收。 [分类备份验收边界](research/WORKFLOW-COVERAGE.md)

## USB 链路、备份相册和短信（2026-12-13）

- Windows 独立候选 `0.0.0.053` 从 `.052` 接续。「供电与诊断」检查 Windows 当前 USB 链路，分别列出速率和集线器端口能力。
- 「照片和视频」可打开本地未加密备份，浏览自建相册的名称与成员，按需查看静态预览。「备份历史」可查看所选备份的纯文本短信。
- 新功能只使用合成数据验收，真实 USB 集线器与 iOS 备份兼容性待授权实测。展开包、日志和证据位于 `build/audit/AEiOU-usb-albums/`。 [工作流矩阵](research/WORKFLOW-COVERAGE.md)

## 本地备份通讯录与 HEIC 批量转换（2026-12-13）

- 独立候选 `0.0.0.052`。备份历史中打开用户选择的本地未加密备份后，可读取并搜索姓名与组织。工具箱支持一次选择最多 12 张 HEIC，分别选择目标目录，各文件独立反馈。
- Windows 新流程使用合成备份和 HEIC 验收。前一版 `.048` 的真机证据仅用于单台 iPhone 的连接、总览、电池和 AFC 根目录。 [覆盖矩阵](research/WORKFLOW-COVERAGE.md)
- 展开包、截图、日志和累计补丁保存在本地 `build/audit/AEiOU-contacts-heic-batch/`。

## Windows 另存设备普通文件验收（2026-12-12）

- 独立候选 `0.0.0.048` 从 `.047` 接续。设备文件 → 读取文件夹 → 普通文件 → 另存为。标准 AFC 只读传输，原生对话框选择本地新文件。
- Windows WebView2 和实际原生保存对话框验证 4 MiB 加 19 字节的合成原件逐字节一致、同名不覆盖、取消选路径、传输取消、断连、切设备、待信任和源条目重定向。
- 展开包、累计补丁、合成截图和日志位于本地 `build/audit/AEiOU-device-file-export/`。真机的公开目录和不同 iOS 版本的位置读取兼容性待另行授权验证。 [覆盖矩阵](research/WORKFLOW-COVERAGE.md)

## Windows 只读设备文件夹浏览和阶段回归（2026-12-12）

- `.046` 的原 EXE 与累计补丁在隔离路径中复核。本轮用该程序重跑连接提示、归档清单、原件导出和已安装应用的最小 Windows 合成流程。分组覆盖矩阵在 `build/audit/AEiOU-stage-046/STAGE-REVIEW.md`。
- `.047` 在桌面侧栏增加「设备文件」，仅列出标准 AFC 服务公开的普通条目和文件大小。合成端到端验证了层级导航、跳过链接、空目录、缺少大小和设备切换。目录搜索、文件正文和通用导出待后续。真机兼容性待验证。
- 源码、独立展开包与截图分别在 `.work/workflow-expansion/source-device-files/` 和 `build/audit/AEiOU-device-files/`。

## Windows 本地目录清单报告（2026-12-12，隔离候选）

- `.046` 在工具箱的本地文件夹浏览增加「保存目录清单」。用户确认 Windows 原生保存框后写入一个 JSON 文件，保留当前层列表的名称、类型、大小、修改时间及裁切或跳过状态。结果来自已显示的列表快照。
- 报告沿用本地目标检查、独立暂存和原子发布。源码在 `.work/workflow-expansion/source-directory-report/`，候选、样本和验收材料位于 `build/audit/AEiOU-directory-report/`。

## Windows 跨文件夹查重（2026-12-12，隔离候选）

- `.045` 的工具箱查重支持通过 Windows 原生选择器逐个添加本地目录，再一次检查选中的目录。取消保留已选项，清空按钮只清空选择。结果列出来源目录和相对路径。
- 跨目录复用大小和 SHA-256 分组，按文件系统标识避免重叠目录和硬链接重复计入。目录联接及其他重解析条目跳过。源码位于 `.work/workflow-expansion/source-multi-folder-duplicates/`，候选与验收材料位于 `build/audit/AEiOU-multi-folder-duplicates/`。

## Windows 本地备份清单搜索（2026-12-12，隔离候选）

- 概览已有基于 Lockdown 的储存概况。`.044` 补齐用户选定的本地备份清单搜索。在「备份历史」打开备份文件夹后，可组合分类与相对路径关键词，在只读 SQLite 清单中检索，再限制每次最多显示 200 条结果。
- Windows 合成夹具包含 205 条普通文件记录。路径搜索可找到初始预览以外的条目，分类关键词进一步缩小范围。切换目录清空筛选，取消保留当前结果。
- 独立源码位于 `.work/workflow-expansion/source-manifest-search/`，本地候选与证据位于 `build/audit/AEiOU-manifest-search/`。

## Windows 已安装应用清单（2026-12-12，隔离候选）

- `.043` 的桌面设备导航新增「已安装应用」。用户主动读取所选且已信任的 USB 设备，列表显示名称、版本与 Bundle ID，可按名称或 Bundle ID 搜索。设备切换时清除旧清单和搜索内容。
- 正式入口通过已有 Lockdown 信任会话启动 Installation Proxy，只发送用户应用 `Browse`。独立 `--workflow-audit=apps` 使用合成协议帧，走同一 plist 解析和界面。真实设备与系统版本兼容性待验收。
- 独立源码位于 `.work/workflow-expansion/source-installed-apps/`。本地展开包与验证记录位于 `build/audit/AEiOU-installed-apps/`。

## Windows 打开现有备份文件夹（2026-12-12，隔离候选）

- 在「备份历史」新增「打开备份文件夹」。使用 Windows 原生选择器明确指定直接包含 `Manifest.db` 的一份备份，复用结构检查并显示清单的域和相对路径。目录允许改名，原目录继续只读，取消保留上一次的显示。
- 此入口只浏览符合结构的非加密快照，外部目录的操作不进入本应用历史。源码接续位置为 `.work/workflow-expansion/source-external-backup/`，独立候选证据见 `build/audit/AEiOU-external-backup/`。

## Windows 本地目录浏览与 HEIC 转 PNG（2026-12-12，隔离候选）

- `.040` 在工具箱增加本地文件夹浏览。使用 Windows 原生选择器授权根目录，逐层显示普通文件和目录、大小与修改时间。Windows 合成验收通过上下级导航、取消、目录联接跳过和原件哈希。
- 工具箱可将一张受支持的本地 HEIC 转为全尺寸 8 位 RGBA PNG。Windows 实测 320 × 224 编码图像按容器标记旋转为 224 × 320，四个色块的位置、原件 SHA-256、取消及同名保护均已核对。
- 展开包、验收记录、覆盖矩阵和累计补丁位于 `build/audit/AEiOU-local-tools/`。HEIC 目前限定单张主图及有限的旋转规格；批量、JPEG、常见带 EXIF 或辅助图的 HEIC 仍在矩阵。 [覆盖矩阵](research/WORKFLOW-COVERAGE.md)

## Windows 备份文件提取与媒体筛选（2026-12-12，隔离候选）

- `.037` 在备份历史清单中增加逐文件提取。使用 Windows 原生保存框，核对 SHA-256 后写入新文件，已有目标保留。实际桌面合成归档覆盖成功、取消、同名、缺失和加密。
- 照片和视频清单可按文件名或来源文件夹搜索，按照片或视频筛选，并按名称或大小排序。实际桌面合成媒体确认跨筛选保留选择，随后导出的两个原件与夹具逐字节一致。
- 展开包、合成截图、验收记录和累计补丁见本地 `build/audit/AEiOU-file-extract/`。真实归档、真实设备及完整尺寸 HEIC 转换仍待验收或实现。 [工作流覆盖矩阵](research/WORKFLOW-COVERAGE.md)

## Windows 连接诊断、查重与备份清单（2026-12-12，隔离候选）

- `.036` 增加连接诊断，在已有只读扫描基础上显示 Windows Apple 服务、USB 枚举和选中设备状态，可重新检查并复制只含枚举状态的报告。
- 工具箱可选择单个本地目录，递归按字节数和 SHA-256 查找重复文件，只列出相对路径。备份历史可针对选中的已归档备份浏览前 200 条普通文件的域和相对路径。
- 交付见本地 `build/audit/AEiOU-workflows/`。本轮只用新建合成文件、合成设备和合成归档。 [工作流覆盖矩阵](research/WORKFLOW-COVERAGE.md)

## Windows 静态 HEIC 缩略图（2026-12-12，隔离候选）

- `.034` 可按需加载单张 `hvc1` 图像的 HEIC 缩略图，使用现有 Windows WIC 和本机已安装的解码器。点击取消、切换设备或重读清单会丢弃当前预览。解码器不可用、无效文件和未支持容器保留相应占位。
- Windows 实际入口验证两份合成 HEIC、JPEG 方向、PNG 缩放、实际取消和清单重读，并复核 HEIC＋MOV 与 JPEG＋MOV 原件 SHA-256。网格和多图 HEIC 预览、未安装解码器的另一台 Windows 和真机待验。
- 展开包、累计补丁、日志和截图位于 `build/audit/AEiOU-heic-thumbs/`。源码与验收脚本在 `.work/heic-thumbnail-integration/`。 [覆盖矩阵](research/INTEGRATION-COVERAGE.md)

## Windows HEIC Live Photo 与备份回归（2026-12-12，隔离候选）

- `.033` 基于核验过的 `.031` 隔离源码。Live Photo 增加由 HEIC 主图 EXIF 提供资产标识的配对，JPEG 和 HEIC 原件经同一只读导出流程验收。双原件 SHA-256 与源文件一致。HEIC 缩略图、Apple Photos 导入播放与真机兼容性待验。
- 本地备份复用原检查逻辑。Rust 和 Windows 实际界面均验证 `finished` 提前写入时，清单缺失、空白、不可读或数据库引用原件缺失都会阻止结构核验。
- 独立展开包、累计补丁、日志和合成截图位于 `build/audit/AEiOU-heic-live-photo/`。源码和两个 Windows 验收脚本位于 `.work/heic-live-photo-integration/`。 [覆盖矩阵](research/INTEGRATION-COVERAGE.md)

## Windows 本地备份历史检查（2026-12-10，隔离候选）

- `.031` 在备份历史增加逐条检查。用户选择已归档的记录后，界面在原任务结果旁显示当前结构检查结果。检查范围包括完成标记、清单和数据文件是否存在。已加密、重解析路径或 SQLite WAL 状态会阻止核验。
- 合成启动入口为 `--backup-inspection-audit`，对应 EXE 同级的独立数据目录。本地审核产物见 `build/audit/AEiOU-backup-check/`。

## Windows 只读电池诊断（2026-12-10，隔离候选）

- `.029` 在 `.026` 媒体候选基础上整合已有电池草稿。供电与诊断页标出 Lockdown 电量和 IORegistry 电池读数来源。容量估算保留充满容量与设计容量两项依据，报告省略设备及部件序列号。
- 单独的 `--battery-audit` 使用三个合成设备，分别提供部分读数、无读数和读取错误。通过 `build/audit/AEiOU-battery-diagnostics/` 中的启动脚本和日志复核。真实设备字段兼容性待验。

## Windows Live Photo 原件导出（2026-12-10，隔离候选）

- `0.0.0.026` 在照片和视频列表增加手动核对。仅在用户勾选范围内、同一资产标识各唯一对应一张 JPEG 和一个 MOV 时提供成对导出。格式、数据缺失和多义结果有独立状态。
- Windows 实际 WebView2 通过合成 AFC 验收正确配对、同名不匹配、重复标识、断连、独立原件导出和双原件中途取消。两个成对导出的原件逐字节匹配合成源，SHA-256 与清单一致。
- 展开包、合成启动入口、截图、日志和累计补丁保存于本地 `build/audit/AEiOU-live-photo/`。真机 AFC、HEIC 配对和 Apple Photos 导入待验或尚未实现，电池诊断草稿留在原项目工作区。 [覆盖矩阵](research/INTEGRATION-COVERAGE.md)

## Windows 媒体缩略图（2026-12-10，隔离候选）

- `0.0.0.025` 增加静态 JPEG、PNG 的列表按需缩略图。沿用已信任设备的只读 `/DCIM` 清单和当前会话，使用 WIC 解码、缩放并重编码 PNG。支持 JPEG EXIF 方向显示。无持久缩略图缓存。
- 实际 Windows WebView2 已显示合成 JPEG、PNG、坏图和未支持格式状态，并通过同窗口原件导出回归。前端测试覆盖旧清单及切换设备时释放预览和丢弃迟到结果。
- 候选、截图、验收日志和累计补丁保存在本地 `build/audit/AEiOU-media-thumbnails/`。HEIC、视频预览与真机兼容性待验证，Live Photo 配对单独推进。 [覆盖矩阵](research/INTEGRATION-COVERAGE.md)

## Windows 原生导出目录选择（2026-12-10，隔离候选）

- `0.0.0.023` 将照片和视频原件导出切换到 Windows 原生文件夹选择器。按本轮授权，仅此入口采用原生对话框，原件导出继续使用项目现有后端。确认产生绑定设备的目录凭证，取消保留之前的凭证，导出前重新校验目录。
- 实际 Windows WebView2 和 Win32 对话框完成选择、两种取消、同名导出和 SHA-256 回归。切换设备时的迟到返回由合成前端测试验证。实机未操作，缩略图和 Live Photo 仍待开发。
- 候选、原生验收日志、截图和累计补丁保存在 `build/audit/AEiOU-native-folder-picker/`。 [覆盖矩阵](research/INTEGRATION-COVERAGE.md)

## 照片与视频原件导出（2026-12-10，隔离候选）

- Windows 候选 `0.0.0.022` 通过现有信任授权、Rust AFC 和 `/DCIM` 清单导出勾选原件。验证选择与设备绑定、256 KiB 分块、进度、取消、完整性校验、同名防覆盖及本地目标目录边界。
- 试用入口带 `--media-export-audit` 时使用独立数据目录及合成设备。Windows WebView2 界面验收保存了成功导出截图和独立 SHA-256 结果。真机未连接，设备及系统的 AFC 位置读取兼容性待确认。
- 交付、运行记录及累计补丁位于本地 `build/audit/AEiOU-original-export/`。缩略图、Live Photo 配对和文件浏览式目标目录选择器仍需后续工作。 [覆盖矩阵](research/INTEGRATION-COVERAGE.md)

## 设备详情隐私回归审查（2026-12-10）

- 通过桌面入口的合成 IPC 响应复现：刷新失败后，设备和底栏进入断开状态，概览仍显示旧序列号并可复制。修复后，刷新失败会清除快照中的序列号，概览仅向已连接、已信任的设备显示序列号。异步详情按当前设备匹配，切换设备时立即隐藏上一台的详情。接口契约仍为 `0.4.0`。
- 修复提交为 `a5ec4f4`。前端 17 项、模拟契约 8 项、Python 原型 14 项、Rust 5 项通过。真实设备用例跳过。Windows 10 22H2 x64 通过生产构建与原生 WebView2 合成 IPC 冒烟。
- 隔离展开包 `0.0.0.017` 和验证记录保存在本地 `build/audit/AEiOU-2026-12-10/`。既有 `0.0.0.016` 可执行文件哈希核对一致。本轮未连接真机、推送或发布。

## 前端彻底重构（2026-12-03，Antigravity，按用户指示）

- **任务指派与职责说明**：虽然 `AGENTS.md` / `INST.md` 规定 Codex 负责正式前端，但用户于 2026-12-03 明确指派 Antigravity 在工作目录下执行前端彻底重构与美术更新，并允许调整必要的后端信息。本节记录本次重构的设计、后端变更与验证证据，供 Codex 与维护者审查。
- **设计系统与视觉重构（Claude 产品气质）**：
  - 删除并从零重写了全部旧前端组件、视图、样式、测试与文案（`frontend/src/components/**`、`views/**`、`styles/**`、`__tests__/**`、`App.tsx`、`i18n/messages.ts`），新目录为 `frontend/src/ui/`、`shell/`、`pages/`、`hooks/`、`styles/`（`tokens.css`、`base.css`、`shell.css`、`ui.css`、`pages.css`）。
  - 色彩（`light` / `dark`）：主底 `#F3EEE4` / `#1F1D1A`、侧栏与底栏 `#EBE4D6` / `#191714`、承托层 `#FBF8F2` / `#292622`、陶土 `#B95C38` / `#E08A62` 仅用于主操作按钮与焦点环、A01 钴蓝 `#2346C4` / `#8EA2F4` 与青色 `#13939E` / `#4CC9D2` 用于连接与数据状态。
  - 字体与合法性：全部使用 Windows / 系统内置字体（展示衬线 `"Sitka Heading", "Sitka Text", Georgia, "Microsoft YaHei UI", "PingFang SC", serif`，正文 `"Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", "PingFang SC", system-ui, sans-serif`，仅许可证全文弹窗使用 `Consolas`），应用仅调用不打包、不联网、不分发第三方字体。
  - 布局与视觉记忆点：左侧 232px 设备与导航栏 + 右侧左对齐内容区（`< 900px` 收起为 64px 图标栏与自绘 tooltip）+ 底部 28px 状态栏（`.shell-foot`）；概览页左侧为 CSS 设备剪影（`DevicePortrait`，iPhone/iPad 比例外壳 + 钴蓝至青色玻璃液体电量与衬线百分比，首次数据到达时单次上升动画并支持 `prefers-reduced-motion`）。保留全自绘控件（无原生 `<select>`），移除了旧设置页中无后端支持的“12.4 MB”虚构缓存数值。
- **后端与契约调整（0.3.1 → 0.4.0）**：
  - [前端契约](../shared/frontend/contract.ts) 升级为 `0.4.0`：新增 `DeviceStorage` 接口并在 `DeviceDetails` 中增加可选字段 `storage?: DeviceStorage | null`；在 `AeiouBackend` 中新增 `readDeviceDetails(deviceId: string): Promise<BackendResult<DeviceDetails>>`。
  - [模拟后端](../shared/frontend/mock.ts) 实现 `readDeviceDetails`，为 `sim-tablet` 返回合成属性、部件与 128 GB 合成存储数据（`source: "Simulated"`），并对 `trust_required` / `device_disconnected` / `device_not_found` 返回对应 `BackendErrorCode`。
  - [desktop.ts](../frontend/src/backend/desktop.ts) 与 [context.tsx](../frontend/src/backend/context.tsx) 在 `AeiouBackend` 中接入 `readDeviceDetails`，并保留原独立导出供冒烟检查使用；[DesktopAppRoot.tsx](../frontend/src/DesktopAppRoot.tsx) 冒烟检查的网格选择器同步更新为 `.shell-foot`（`foot`）和 `.shell-main`（`main`）。
  - [device_details.rs](../src-tauri/src/device_details.rs) 新增只读 `Lockdown` `com.apple.disk_usage` 域读取（`TotalDiskCapacity`、`TotalDataCapacity`、`TotalDataAvailable`、`TotalSystemCapacity`、`TotalSystemAvailable`，校验可用量不超过对应容量），读取失败时静默省略 `storage` 字段而不影响其余详情返回。
- **验证证据（本轮未使用真机）**：
  - 前端类型检查：`npm.cmd --prefix frontend run typecheck` 通过（0 错误）。
  - 前端集成测试（模拟 + 桌面桥接 mock）：`npm.cmd --prefix frontend test` 通过（`App.test.tsx` 10 项 + `DesktopAppRoot.test.tsx` 5 项，共 15 项通过）。
  - 前端生产构建：`npm.cmd --prefix frontend run build` 通过。
  - 模拟契约测试：`node --test tests/frontend-mock.test.mjs` 通过（8 项通过）。
  - Python 原型测试：`unittest discover -s tests -v` 通过（14 项通过）。
  - Rust 单元测试：通过本地 `.work/crates-https-cache` 与 `AWS_LC_SYS_*` 环境变量运行 `cargo test --locked --target x86_64-pc-windows-msvc`，5 项通过（含新增 `parses_disk_usage_and_discards_out_of_range_available`）、1 项真机审计按预期跳过。
  - 原生桌面构建与冒烟：通过 `.work/crates-https-build.py`（进程级 `safe.directory`）完成发布构建并输出 `Verified AEiOU Windows version, WebView2 IPC, and portable profile.`，生成 `build/AEiOU-Unpack-x64/AEiOU.exe`（`0.0.0.016`）。
  - 浏览器视觉截图复核：本机 AUIT `webview_browser` 工具超时未响应（`BLOCKED / SITE_BROKEN_OR_UNATTAINABLE`），未能完成实机截图核验。
- **待办与已知限制**：
  - 缓存清理后端 API 与原生目录浏览器待后续实现（设置页当前如实提示将在后续版本提供）。
  - 原生后端实时供电功率字段（端口输出、设备输入）当前仍待硬件/驱动层实现，`unavailable` 均显示为“未报告”。
  - `com.apple.disk_usage` 存储读取已在 Rust 单元测试中验证解析与边界裁剪，尚未连接真机验证。
  - 独立运行 `cargo test` 时需使用 `.work/crates-https-cache` 代理并设置 `AWS_LC_SYS_CFLAGS="/utf-8 /std:c11"`、`AWS_LC_SYS_PREBUILT_NASM=1`、`AWS_LC_SYS_NO_JITTER_ENTROPY=1`。

## 设备详细信息与本地审计（2026-12-03）

- 维护者允许对唯一已连接的 USB 真机执行只读调试。通过已有信任查询到整机、电池、主板、基带和存储控制器序列号。设备同时返回型号、系统和部分电池属性。记录只保存字段名称和来源。
- 概览和诊断省略没有读数的设备指标。部件详情按需读取，保修到期日使用 Apple 官方设置或查询入口。复制诊断 JSON 时省略设备和部件序列号。 [设备接口](API.md)
- 展开包固定输出到 `build/AEiOU-Unpack-x64/`，包含可执行文件、版本清单、GPLv3 全文及 KamiyaShizumi 的 2026 年版权署名。 [本地审计构建](BUILD.md)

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
