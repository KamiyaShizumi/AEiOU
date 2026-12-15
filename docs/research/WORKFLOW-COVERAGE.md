# AEiOU 工作流覆盖矩阵

2026-12-15。此轮核对 0.5.0.001 的主屏幕和已安装应用入口。其余条目保留各自验收版本。**可用**表示已有入口并通过所述基本流程，**部分**表示尚有未交付或待真实验证环节，**待做**表示当前没有对应入口。

**工作流共 78 项**。可用 36 项，部分 19 项，待做 12 项，暂缓 10 项，排除 1 项。统计覆盖具有状态和优先级的工作流。真机证据均指 `.048` 在单台 iPhone 上的只读验收。

## 上游版本和证据

| 项目 | 对照版本与范围 |
| --- | --- |
| F：用户指定的 iDescriptor fork | C++/Qt `0.1.2`，提交 `f3dcebac292586bc77e5152ce15f4062ef9e40d8`。按其公开源码中的主窗口、设备、相册和文件浏览入口核对。 [README][fork] / [CMake][f-cmake] / [许可][f-license] |
| I：iDescriptor 官方 Rust/Qt | GitHub 最新稳定 `v0.6.2`，发布页指向 `28118cc`，Rust 清单为 AGPL-3.0-or-later。设备备份在该版本仍标为实验性。 [发布][release] / [README][official] / [Rust 清单][i-cargo] |
| O：OrchardBridge | 稳定 `v2.2026.09.19`，`8277297ef783c02bd62f32955b8c3e77a8ecb8ca`。Windows、MIT、固定 pymobiledevice3 `11.15.5`。按设备、图库、全备份、工具箱和设置核对。 [发布][o-release] / [README][orchard] / [依赖][o-req] |
| A：爱思助手 | 官方公开帮助用于对照连接排障、分类备份、查重与验机路径。仅根据指南列出可观察流程。 [连接][a-connection] / [备份][a-backup] / [查重][a-duplicate] |
| P：pymobiledevice3 | 按 OrchardBridge 固定的 `v11.15.5` 对照 Lockdown、Diagnostics、AFC 与 MobileBackup2。当前运行时仍使用 AEiOU 的 Rust。 [许可与依赖][p-license] / [连接][lockdown] / [备份][p-backup] |

AEiOU 独立实现。上游代码、驱动、素材和二进制未并入候选。P0 优先打通操作，P1 扩展常用流程，P2 后续能力。标为授权的流程需要单独得到同意。

## 补充对标

| 工具 | 可复用的工作流与证据 | 本轮范围 |
| --- | --- | --- |
| iMazing 通讯录，官方指南 | 选已有本地备份并单独浏览、选择和导出。指南列 vCard、CSV、Excel，内部实现无公开源码。 [官方指南][im-contacts] | 本次交付只读浏览和搜索。vCard、CSV 保留待做。 |
| Phosphor `v1.5.0`，MIT | 固定提交 `263f4ab3d65310c16d89619f07395976077e8e4f`。源码从清单定位 HomeDomain SQLite，读取 `ABPerson` 并对缺数据库和缺表分别报错。备份页支持分类和搜索。 [读取源码][ph-contacts] / [浏览源码][ph-browser] / [许可][ph-license] | 独立实现本地未加密快照读取。未引入 macOS 组件、通讯录照片、导出或其他访问方式。 |
| AppleFileViewer `v1.0.0`，MIT | 固定提交 `a7b31302c1eebef6e96b41277517ad4ba6ab4381`。源码定位通讯录数据库、处理缺失、按姓名或组织筛选。其模块将缺数据库及部分表差异归为无数据；AEiOU 分别显示空、缺文件和不支持。跨平台与其他分类的覆盖来自其 README，本次未运行。 [数据库入口][afv-db] / [查询][afv-list] / [界面][afv-ui] / [许可][afv-license] | 独立实现姓名与组织浏览。其他分类、全局搜索和导出分别列待做。 |
| iMazing Converter、XnConvert，公开工作流 | iMazing 指南显示先选图像再选输出。XnConvert 指南显示输入队列、操作、目标设置和结果。 [iMazing Converter][im-convert] / [XnConvert][xn-convert] | 输入与目标分开选择，逐项反馈。JPEG、质量设置及转码动作仍待做。 |
| libheif `v1.23.7`，LGPL-3.0-or-later | 公开 API 分别识别主图、计数或列出容器内图像，文档说明方向及元数据处理。 [API][heif-api] / [说明][heif-readme] / [许可][heif-license] | 区分一批 HEIC 文件和单容器多图。继续使用 Windows WIC，不增加运行时依赖。 |

正式界面优先参考 iDescriptor。新增列表和筛选沿用 AEiOU 现有备份与工具箱样式，参考 Apple 的搜索与状态反馈指南。 [搜索][hig-search] / [反馈][hig-feedback]

## 连接、设备与供电

| 用户操作 | 上游 | AEiOU 入口与状态 | 优先级 | 证据或验收标准 |
| --- | --- | --- | --- | --- |
| 查看驱动服务安装、运行和失败状态 | [O][orchard] / [A][a-connection] | 可用。连接诊断 | P0 | 真机 `.048` 显示服务运行中。Windows 合成覆盖缺失、停止、未知和枚举失败。 |
| 识别 USB 设备并选择目标 | [F][fork-window] / [I][official] / [O][ob-device] | 可用。设备栏切换 | P0 | 真机 `.048` 识别一台 iPhone。Windows 合成验证多设备切换。 |
| 区分未信任、锁定、断连和无效响应 | [O][ob-device] / [A][a-connection] / [P][lockdown] | 可用。连接诊断 | P0 | 真机 `.048` 验证已有信任。Windows 合成覆盖待信任、锁定、断连与错误。 |
| 手动重新检查与复制脱敏诊断 | [A][a-connection] / [O][ob-report] | 可用。连接诊断 → 重新检查／复制报告 | P0 | Windows 合成报告只含状态、数量和版本，不含设备 ID 或序列号。 |
| 无线连接受信任设备 | [I][official] | 待做 | P2 | 正常授权后识别已有无线会话，多设备切换且地址不进入报告。 |
| 查看设备型号、系统、整机串号及保修入口 | [F][fork-device] / [O][ob-device] / [A][a-verify] | 部分。概览已可读已有授权字段并打开 Apple 保修页 | P1 | 真机 `.048` 型号、版本及构建号、整机序列号有值。保修期限未回填，仍需用户查询。 |
| 名称、空间使用和容量原始值 | [F][fork-device] / [O][ob-device] | 部分。概览有型号和 Lockdown 存储字段 | P1 | 真机 `.048` 存储概览有值。设备名称及原始空间值未逐项比对。 |
| 选定部件序列号与 MobileGestalt 属性 | [F][fork] / [I][official] / [P][p-diag] | 部分。概览部件及来源，受保护字段按实际响应 | P1 | 真机 `.048` 返回主板、电池、基带和存储控制器字段。Windows 合成验证来源和缺失，其他部件待验。 |
| 查看电量、循环、电压、设计与充满容量 | [I][official] / [F][fork-device] / [O][ob-device] | 可用。供电与诊断 | P1 | 真机 `.048` 返回电量、循环次数、电压和设计容量，未返回满充容量。Windows 合成覆盖零值、来源、缺失与切换。 |
| 查看最大容量与电池健康信息 | [I][official] / [F][fork-device] | 部分。现有容量比明确标为估算 | P1 | 真机 `.048` 因缺满充容量而未显示估算。Windows 合成已验估算标注。官方健康读数待核对。 |
| 查看所选设备的 USB 连接、协商速率、设备速率能力和端口类型 | [Microsoft][usb-view] | 可用。供电与诊断 → 检查 USB 连接 | P0 | Windows 0.5.1.002 合成覆盖无设备、断连、连线速率和设备能力分离、USB-C 正向标志、未知和切换。真实驱动、Apple 设备关联及 USB 集线器报告覆盖待验。 |
| 读取配件或线材身份、型号或 E-Marker | [Microsoft][usb-ex-v2] | 待做。当前无已验证的身份读取能力 | P2 | 需要可直接提供身份或 E-Marker 的硬件和获授权实测。`.053` 的 Windows USB 链路证据仅覆盖当前协商速率及集线器端口能力。 |
| 查看充电状态及主机、线缆、协商和设备输入 | [I][official] / [F][fork] | 部分。供电与诊断已有模型和状态显示 | P2 | 仅交付可测读数，缺失项继续标明。需要外部测量及授权真机。 |
| 部件与线缆真伪结论 | [I][official] / [A][a-verify] | 暂缓。保留现有字段来源与可分享脱敏结果 | P2 | 可核验官方或受控对照依据齐备后再评估结论。 |
| 局域网设备发现和在线监控 | [I][official] / [F][fork] | 待做 | P2 | 用户启动后只在测试网段发现设备，关闭后无扫描。 |

## 照片、文件与本地工具

| 用户操作 | 上游 | AEiOU 入口与状态 | 优先级 | 证据或验收标准 |
| --- | --- | --- | --- | --- |
| 列出 DCIM 本地原件 | [O][orchard] / [P][afc] | 可用。照片和视频 → 读取清单 | P0 | Windows 合成 AFC、目录与断连已验；真实 iOS 待读。 |
| 从选定的本地未加密备份按名称浏览自建相册、成员和静态预览 | [AppleFileViewer][afv-albums] / [iMazing][im-photos] / [A][a-photos] | 可用。照片和视频 → 打开备份相册 | P1 | Windows `0.0.0.053` 合成覆盖跨 DCIM 目录的真实成员、同一照片属于多个相册、预览、空、缺失与不支持。真实备份版本兼容性待验。 |
| 从本地未加密备份成组导出自建相册原件 | [iMazing][im-photos] / [A][a-photos] | 可用。照片和视频 → 打开备份相册 → 选择成员并导出 | P1 | Windows `0.0.0.054` 合成逐字节验证两份原件、同名拒绝、缺失反馈、取消和相册切换。真实备份待验。 |
| 在已信任设备上浏览原生相册、智能相册及按组导出 | [I][gallery-release] / [F][fork-gallery] / [iMazing][im-photos] / [A][a-photos] | 部分。当前有实时 DCIM 文件和离线备份自建相册 | P1 | 经正常授权获得实时相册元数据后再验。本地未加密备份的成组导出已单独验收。 |
| 搜索文件名或来源文件夹，按照片或视频筛选，按名称或大小排序 | [O][orchard] / [F][fork-gallery] | 可用。照片和视频 → 读取清单 | P0 | Windows `.037` 合成 AFC 验证大小写混合搜索、空结果、两种媒体类型、两种排序及实际导出。 |
| 批量全选、取消全选和跨筛选保留选中 | [O][orchard] | 部分。支持逐项勾选和跨筛选保留，批量全选和取消全选待做 | P1 | Windows `.037` 实际导出一个隐藏已选项和一个可见已选项，两个 SHA-256 均与原件一致。 |
| 按需看 JPEG 和静态 PNG 缩略图 | [I][official] / [O][orchard] / [F][fork-gallery] | 可用。照片列表加载缩略图 | P1 | Windows 实际 JPEG 方向和 PNG 尺寸已验。 |
| 按需看 HEIC 缩略图及失败占位 | [I][official] / [O][orchard] | 部分。单张 hvc1 主图用现有 WIC | P2 | Windows 合成已验单主图、取消、坏图。网格、RAW、视频预览待做。 |
| 选择本地目录并保留原件导出 | [O][orchard] / [F][fork-gallery] | 可用。选择目录 → 导出所选原件 | P0 | Windows 原生选择、分块、SHA-256、同名保留和取消已验。 |
| 导出进度、错误重试、断连和冲突处理 | [O][ob-backup] / [I][release] | 部分。进度、断连、取消和自动重名已可用 | P1 | Windows 合成有对应证据。逐文件失败后继续、用户选择冲突策略待做。 |
| 核对 Live Photo 并保存照片和 MOV | [Apple][live] / [I][official] | 可用。照片列表 → 核对 Live Photo → 导出这对原件 | P1 | Windows 合成 HEIC、JPEG 两组逐件 SHA-256；Mac Apple Photos 导入与播放待验。 |
| 将单张本地 HEIC 转为完整尺寸 PNG | [O][orchard] | 可用。工具箱 → HEIC 转 PNG。限受支持的静态单主图 | P0 | Windows `.040` 合成验收 224 × 320 PNG、四象限旋转、原件 SHA-256、取消与同名保护。 |
| 多选本地 HEIC 转为完整尺寸 PNG | [iMazing][im-convert] / [XnConvert][xn-convert] / [O][orchard] | 可用。工具箱 → HEIC 转 PNG → 批量转换 HEIC | P1 | Windows `0.0.0.052` 合成验证原生多选、目标目录、取消、有效 PNG、失败项和同名保护。 |
| 单个 HEIF 容器处理多图、复杂方向及 JPEG 输出 | [libheif][heif-api] / [iMazing][im-convert] | 待做 | P2 | 区分容器内辅助图和独立主图，分别验收方向、元数据处理及 JPEG 输出。 |
| 媒体导出后转码及格式、质量与并发选项 | [O][orchard] | 待做 | P1 | 原件校验成功，再向新目录写转换副本，转换失败保留原件。 |
| 跨本地文件夹查重并显示相对路径 | [O][orchard] / [A][a-duplicate] | 可用。工具箱 → 添加文件夹 → 查找重复文件 | P0 | Windows `.045` 合成验收逐个选择和取消，同内容跨目录归组，重叠目录和硬链接只计一次，跳过指向根外的联接。 |
| 将多个文件夹拖入查重 | [O][orchard] / [A][a-duplicate] | 待做。当前可用原生选择器逐个添加 | P1 | 接收用户拖入的本地目录后应用同一目录约束与分组。 |
| 移动或删除重复文件 | [O][orchard] / [A][a-duplicate] | 暂缓 | 授权 | 需单独授权并验证恢复。 |
| 逐层浏览用户选中的本地文件夹 | 本地工具 | 可用。工具箱 → 浏览本地文件夹 | P0 | Windows `.040` 合成验收原生选择、上下级导航、大小和修改时间、取消及实际目录联接跳过。 |
| 将当前本地目录清单保存为 JSON | 本地工具 | 可用。工具箱 → 浏览本地文件夹 → 保存目录清单 | P1 | Windows `.046` 合成验收取消、同名拒绝、Unicode 文件名、跳过状态和 502 项目录的 500 项截断。 |
| 正常授权的设备文件根目录浏览与搜索 | [I][official] / [F][fork-files] / [P][afc] | 部分。`.047` 的「设备文件」已支持标准 AFC 根内只读浏览。目录搜索待做 | P0 | 真机 `.048` AFC 虚拟根可列出且可见 DCIM。Windows 合成验收层级、链接、普通文件和设备切换。 |
| 从标准 AFC 保存一个普通文件 | [F][fork-files] / [I][release] / [P][afc] | 可用。设备文件 → 另存为 → Windows 原生保存 | P0 | Windows `.048` 合成端到端验证逐字节及 SHA-256、同名、取消、断连、换设备和源条目变为链接。真机只验过根目录与 DCIM 可见性。文件内容、分块传输及另存待另行授权。 |
| 收藏路径、筛选或搜索目录、文件夹或多文件导出 | [F][fork-files] / [I][release] | 待做 | P2 | 现有基本浏览和单文件另存可用，各扩展工作流分别验收。 |
| 从桌面导入或删除设备文件及照片 | [I][official] / [F][fork] | 暂缓 | 授权 | 写设备，需要单独授权和可回退的真机验证。 |
| 无线图库导入及 Shortcuts 工作流 | [I][official] / [F][fork] | 暂缓 | 授权 | 涉及设备端设置及网络数据传输。 |

## 备份、主机与设置

| 用户操作 | 上游 | AEiOU 入口与状态 | 优先级 | 证据或验收标准 |
| --- | --- | --- | --- | --- |
| 创建本地完整设备备份 | [O][ob-backup] / [I][official] / [P][p-backup] / [A][a-backup] | 部分。备份 → 完整备份，有正常信任的后端 | P0 | Windows 协议、校验和提交有合成证据。真实完整备份待授权。 |
| 增量备份继承有效本地底本 | [P][p-backup] / [A][a-backup] | 部分。备份 → 增量备份 | P1 | 本地合成底本复制与比对已验。真实增量内容与兼容性待验。 |
| 取消备份、分离暂存与成功历史 | [O][ob-backup] / [P][p-backup] | 可用。备份任务和历史 | P0 | Rust 合成事务和原件保护已验；Windows 真机中断待验。 |
| 检查备份状态、清单和缺失原件 | [P][p-backup] / [I][official] | 可用。备份历史 → 检查备份 | P0 | Windows .031/.033 合成覆盖提前完成标记、空或缺失清单、缺原件。 |
| 选择历史备份并浏览清单 | [A][a-backup] / [P][p-backup] | 可用。备份历史 → 浏览备份清单 | P0 | Windows 合成显示分类和相对路径，缺失原件时阻止读取。实际用户备份内容未验。 |
| 打开 AEiOU 历史之外的一份本地备份 | [A][a-backup] / [P][p-backup] | 可用。备份历史 → 打开备份文件夹 | P0 | Windows `.041` 合成验收独立选择、取消保留、缺文件与加密反馈，源文件 SHA-256 一致。真实备份兼容性待验。 |
| 从非加密备份提取一个普通文件 | [A][a-backup] / [A][a-view] | 可用。备份历史 → 浏览备份清单 → 提取文件 | P0 | Windows `.037` 合成验收保存、取消、已有目标、缺少源文件和加密拒绝。导出文件与备份原件的 SHA-256 一致。 |
| 按备份分类和相对路径搜索本地清单 | [A][a-backup] / [A][a-view] | 可用。备份历史 → 打开备份文件夹 → 搜索备份清单 | P1 | Windows `.044` 合成清单共 205 条，验证超出初始预览的结果、组合查询、取消以及备份原件不变。 |
| 从应用历史任务行直接搜索清单 | [A][a-backup] / [A][a-view] | 待做。当前可通过上方目录选择入口搜索指定备份 | P2 | 在已有任务行内定位结果并保留原有单文件提取操作。 |
| 浏览和搜索所选本地未加密备份的通讯录 | [iMazing][im-contacts] / [Phosphor][ph-contacts] / [AppleFileViewer][afv-ui] / [A][a-view] | 可用。备份历史 → 打开备份文件夹 → 查看通讯录 | P1 | Windows `0.0.0.052` 合成验证姓名、组织、筛选、空库及格式反馈，真实备份未验。 |
| 将通讯录另存为 vCard 或 CSV | [iMazing][im-contacts] / [Phosphor][ph-contacts] / [AppleFileViewer][afv-ui] | 待做 | P2 | 用户选择导出对象及新文件，单独核对隐私字段和导出格式。 |
| 浏览和搜索本地未加密备份的纯文本短信与 iMessage | [A][a-view] / [AppleFileViewer][afv-messages] | 可用。备份历史 → 打开备份文件夹 → 查看短信 | P1 | Windows `0.0.0.053` 合成验证正文、收发、时间、搜索、空与缺库；真实备份未验。 |
| 浏览所选未加密备份的备忘录索引 | [A][a-view] / [AppleFileViewer][afv-notes] | 可用。备份历史 → 打开备份文件夹 → 查看备忘录 | P1 | Windows `0.0.0.054` 合成验证标题、文件夹、摘要、搜索、空和缺库。独立保护的条目隐藏标题、文件夹和摘要。富文本正文、附件及导出待做。 |
| 浏览、试听及导出两类本地备份的语音备忘录逐项原件 | [iOS 备份清单案例](https://dariusf.github.io/blog/ios-backups/) | 可用。备份 → 打开备份 → 语音备忘录 | P1 | Windows 0.6.0.001 合成验收受支持的 M4A 原件，保留同名及逐项结果。备忘录自定义标题、组合录音、iCloud 及真实备份兼容性另行核对。 |
| 浏览和按条件导出两种本地备份的普通日历事件 | [iOS 日历数据库结构](https://github.com/novkostya/ios-backup-parser/blob/v0.4.0/docs/schemas/calendar.md) / [RFC 5545](https://www.rfc-editor.org/rfc/rfc5545) | 可用。备份 → 打开备份 → 备份日历 | P1 | Windows 0.7.0.004 合成验证筛选、普通和全天事件、时区、可确认的重复与例外日期。复杂重复、独立改期及真实备份另验。 |
| 按类型浏览通话记录或应用数据 | [Apple][apple-encrypted] / [A][a-view] / [AppleFileViewer][afv-ui] | 待做 | P2 | Apple 将通话记录列为加密备份可包含的数据。继续接入已存在的原密码会话后，用合成通话数据库验收时间、方向、时长及搜索。应用数据另按实际可访问范围验收。 |
| 选择设备备份目录、查看目标可用空间 | [O][orchard] / [A][a-backup] | 部分。便携版当前固定设备备份目录 | P1 | 独立文件夹授权、不会覆盖既有备份，保留失败和取消。 |
| 本地未加密和加密备份共用清单、全库搜索及原件预览 | [A][a-view] / [AppleFileViewer][afv-ui] | 可用。两类备份共用全库搜索、计数、分页、文档／相机原件／其他分类及跨页勾选 | P1 | 提供受支持 JPEG、PNG 和有界 UTF-8 文本预览，其他文件显示基本信息。真实备份与未支持预览格式待验。 |
| 本地加密 iPhone 备份用原密码查看清单及另存一个支持的普通原件 | [Apple][apple-encrypted] / [AppleFileViewer][afv-ui] | 可用。备份历史 → 打开加密备份 → 解锁备份 → 另存原件 | P1 | Windows `0.0.0.055` 在独立生成的合成备份上验正确及错误密码、取消、坏清单与坏原件、同名拒绝、源哈希及锁定。真实备份与机型覆盖待验。 |
| 浏览正确解锁的加密备份通讯录 | [iMazing][im-contacts] / [AppleFileViewer][afv-ui] | 待做。现有原密码会话先支持清单和受支持的单原件 | P1 | 使用合成通讯录与同一只读会话，锁定、切换及关闭后清除内容。 |
| 多选另存受支持的普通备份原件 | [A][a-view] / [AppleFileViewer][afv-ui] | 可用。两类备份可跨页和分类勾选，覆盖文档、相机目录和其他普通原件 | P1 | 20 项不再是导出上限，内部按 48 项处理。备份目录之外保存，写入前后校验，取消保留已写完项目。Windows 10 NTFS 合成验收覆盖进程强制终止后两种备份均即时清除持有的暂存。 |
| 从用户所选本地备份按文件或分类导出 | [A][a-view] / [AppleFileViewer][afv-ui] | 可用。支持所选文件、全部筛选结果和整个当前分类，保留数据域和相对路径 | P1 | 每个输入陈述保存、跳过已有、缺失、损坏、不支持或写入失败。结构化数据与常用格式仍依类别。 |
| 将所选本地备份中受支持的普通原件完整导出 | [A][a-backup] / [AppleFileViewer][afv-ui] | 部分。已有整份备份原件导出，使用可靠条数和单项结果 | P1 | 覆盖已支持文件系统和现代清单中的普通记录。加密需要原密码及可校验的 MBFile 记录。真实设备产生的备份、旧格式和独立保护类别尚待验证。 |
| 创建加密备份或全量、分类恢复到设备 | [A][a-backup] / [P][p-backup] | 暂缓 | 授权 | 涉及设备写入或备份加密设置变更，另行授权和验收。 |
| 中英文、系统主题和字号 | [I][release] / [O][orchard] | 部分。设置支持中英及跟随系统主题，字号待做 | P1 | 中英切换、系统主题和 Windows 辅助字号分别验收。 |
| 管理原件与缩略图缓存 | [O][orchard] | 部分。缩略图仅内存和上限管理 | P2 | 文件缓存、用量与用户确认清理另验。 |
| 保存本地可读的脱敏诊断报告 | [A][a-device] / [O][ob-report] | 可用。供电与诊断 → 保存脱敏诊断报告 | P1 | Windows `0.0.0.054` 合成原生保存、取消、同名拒绝和字段脱敏。TXT 实测包含可用 USB 读数、来源和未知状态。 |
| 日志、离线故障报告和公开资料入口 | [O][ob-report] / [A][a-connection] | 部分。关于／诊断支持脱敏 JSON 和本地 TXT，连接页支持脱敏复制 | P1 | 合成验证复制内容；本地日志浏览和用户主动附档待做。 |
| 便携包、更新检查和驱动安装 | [I][release] / [O][o-release] / [A][a-connection] | 部分。本地可审计便携包和驱动状态已可用 | P2 | 更新、驱动安装和卸载授权单独验证。 |

### 本地 iPhone 备份查看与导出验收

目标覆盖未加密备份，以及所有者使用原密码正常解锁的加密备份。两者都需要查看和导出备份实际包含、且以正常授权可读的数据。两类备份已有全库筛选、分页、基础预览及按范围导出。加密归档须用原密码访问，无法读取的记录继续逐项显示缺失、损坏或不支持。结构化类别解析独立推进。

1. **首期解锁与查看**。用户亲自在应用内输入自己设置的原密码，应用在本机只读打开用户选择的加密备份。可识别的密码错误、备份损坏和不支持格式分别反馈。密码和解锁材料仅供本次会话使用，密码不保存、不写日志；关闭、取消或切换备份时清除敏感会话材料。
2. **共用查看流程**。两类备份共用文件清单、搜索和按清单定位原件。分类逐步提供可读界面和常用格式导出，未知格式在原件可读时仍可保存。每个类别明确标记「已支持查看与导出」「仅可导出原件」「备份中缺失」或「另受保护」。未入备份或只存在于 iCloud 的内容不出现在结果中；损坏的条目标明失败，独立保护的条目标明无法按当前授权读取。
3. **导出与验收**。支持用户选定的单个或多个文件、一个分类以及整份备份的可访问原件，按照各自适用的格式导出。用户明确选择目标，写入前提示明文导出的隐私风险。禁止覆盖源备份或已有目标，保留成功、缺失、受保护和失败的结果。以自建合成夹具验收两类备份的查看、范围、多选和全量导出，核对原件字节、源备份哈希及关闭后的会话清除。

本待办只覆盖正常密码解锁和本地只读查看。密码破解、尝试猜测、绕过独立保护、实际个人备份或真机测试、上传、恢复和改写备份均排除在本次规划及验收范围之外。

## 远程与受限功能

| 用户操作 | 上游 | AEiOU 入口与状态 | 优先级 | 证据或验收标准 |
| --- | --- | --- | --- | --- |
| AirPlay 镜像、音频、缩放和旋转 | [I][release60] / [F][fork] | 暂缓 | P2 | 隔离网段和授权设备验收，关闭接收时不监听。 |
| Live Screen 有线投屏 | [I][official] / [F][fork] | 待做 | P2 | 只读屏幕会话的支持范围经授权核对。 |
| 查看和搜索已安装的用户应用 | [I][official] / [F][fork] | 可用。已安装应用 → 读取应用列表。名称、版本与 Bundle ID | P0 | Windows 0.5.0.001 合成回归名称和 Bundle ID 搜索、版本缺失、服务拒绝及切换设备。真机和系统版本兼容性待验。 |
| 查看 Dock、主屏幕与文件夹图标顺序 | [libimobiledevice SpringBoard 服务](https://github.com/libimobiledevice/libimobiledevice/blob/master/src/sbservices.c) / [go-ios v1.3.2 布局结构](https://github.com/danielpaulus/go-ios/blob/v1.3.2/ios/springboard/unmarshal.go) | 部分。已安装应用 → 读取主屏幕布局。显示页面、文件夹子页、明确标出的空槽与未知条目 | P0 | Windows 0.5.0.001 合成验收布局及应用匹配。待在经授权的 iPhone 核对服务可用性、返回字段及设备实际顺序。无设备提供坐标时显示返回顺序。 |
| App Store 登录、下载、安装与卸载 | [I][official] / [F][fork] | 暂缓 | 授权 | 账号与设备写入分别取得授权。 |
| iFuse 挂载和写入 | [I][official] / [F][fork] | 暂缓 | 授权 | 先交付应用内只读浏览。驱动挂载和写入另行评估。 |
| 普通重启、关机、进入恢复模式 | [F][fork] | 暂缓 | 授权 | 现阶段仅记录上游入口。 |
| 开发者磁盘镜像、模拟定位 | [I][official] / [F][fork] | 暂缓 | 授权 | 属于设备状态变更，跟随独立授权。 |
| 越狱 SSH、保护绕过、刷机和抹除 | [I][official] / [F][fork] | 排除 | 边界 | 当前只读整合范围。 |

## 以爱思助手公开操作路径为主的差距

| 类别 | 爱思助手公开操作 | AEiOU 现况与下一项完整流程 |
| --- | --- | --- |
| 验机与设备诊断 | 从「设备信息」打开验机报告，逐项查看设备与部件字段。 [字段][a-device] / [验机报告][a-hardware] | 目前可在本地保存脱敏 TXT，汇总设备、连接、电池、储存和已检查 USB 链路。下一步可补部件读数可用性与可比较的历史诊断报告。配件和线材身份仍待取得直接硬件或协议证据。当前 USB 链路诊断只覆盖协商速率及端口协议。 |
| 照片视频 | 打开「照片」，按相簿选中多项或整个相簿并选择目标目录。 [相册与导出][a-photos] | 目前有 DCIM 原件导出，以及本地备份相册预览和成组导出，逐项显示缺失和同名。下一步可补视频预览及导出后的可选整理方式。实时相册另需受支持的元数据及正常信任。 |
| 备份分类 | 从「全备份文件管理」选备份，按类型查看通讯录、短信、通话记录或备忘录，部分类型可导出。 [分类查看][a-view] | 已有纯文本短信、通讯录、备份相册和备忘录索引。通话记录安排在原密码解锁之后；备忘录正文、附件与导出另行验证。分类文件缺失时明确提示。两类本地备份可分页浏览、预览和按范围导出受支持的普通原件。加密相册、通讯录、短信、通话记录及其他分类解析继续分期。恢复及设备写入另行授权。 |
| 应用与文件 | 通过「应用」或「文件管理」分别处理设备应用和可访问文件。 [应用和文件入口][a-sections] / [设备文件][a-files] | 已可列表、搜索应用，以及浏览标准 AFC 并另存单个文件。最小下一步是把用户选定的应用或当前公开目录生成新的本地库存清单，不含整机标识，也不安装、卸载或写设备。 |
| 本地工具箱 | 从工具箱选择照片并按重复组查看。 [图片去重][a-duplicate] | 目前已有跨目录哈希查重和 HEIC 批量转换。后续可给重复照片加可预览分组并导出本地结果清单。相似图算法需要明确证据，删除和移动另行授权。 |

按预期用途与可验证成本排序，下一批优先考虑两类备份的统一浏览入口、在原密码会话上接入通讯录与通话记录、应用或文件库存，以及备忘录正文。本地备份查看与导出是独立后续事项。未将规划或上游文档描述计入 AEiOU 已实现数量。禁止将锁状态、受保护的数据或写入型工作流当作常规只读功能。

## 本轮新增来源

- USB 按 Windows USBView 的集线器查询思路独立实现。EX 提供基础状态，EX_V2 提供当前 SuperSpeed 标志和当前集线器端口协议，Apple USB 设备串号仅在进程内用于与已选择 usbmux 设备关联。EX 单独报告 HighSpeed 时可缺少 SuperSpeed 信息，因此本实现会保留未知。 [USBView][usb-view] / [EX][usb-ex] / [EX_V2][usb-ex-v2] / [标志][usb-flags] / [描述符][usb-descriptor]
- 对照 iDescriptor 的图库浏览与 iMazing 的相册切换和备份图库流程。备份中相册关系和短信位置由固定提交的 AppleFileViewer 源码核对，按 AEiOU 的 Rust 只读入口独立实现。 [iDescriptor 图库][idesc-gallery] / [iMazing 图库][im-photos] / [相册映射][afv-albums] / [备份图库位置][afv-photo-db] / [短信位置][afv-messages] / [Apple HIG][hig-collections]

[fork]: https://github.com/djpinky/idescriptor/blob/f3dcebac292586bc77e5152ce15f4062ef9e40d8/README.md
[fork-window]: https://github.com/djpinky/idescriptor/blob/f3dcebac292586bc77e5152ce15f4062ef9e40d8/src/mainwindow.cpp
[fork-device]: https://github.com/djpinky/idescriptor/blob/f3dcebac292586bc77e5152ce15f4062ef9e40d8/src/deviceinfowidget.cpp
[fork-gallery]: https://github.com/djpinky/idescriptor/blob/f3dcebac292586bc77e5152ce15f4062ef9e40d8/src/gallerywidget.cpp
[fork-files]: https://github.com/djpinky/idescriptor/blob/f3dcebac292586bc77e5152ce15f4062ef9e40d8/src/fileexplorerwidget.cpp
[f-cmake]: https://github.com/djpinky/idescriptor/blob/f3dcebac292586bc77e5152ce15f4062ef9e40d8/CMakeLists.txt
[f-license]: https://github.com/djpinky/idescriptor/blob/f3dcebac292586bc77e5152ce15f4062ef9e40d8/LICENSE
[release]: https://github.com/iDescriptor/iDescriptor/releases/tag/v0.6.2
[release60]: https://github.com/iDescriptor/iDescriptor/releases/tag/v0.6.0
[gallery-release]: https://github.com/iDescriptor/iDescriptor/releases/tag/v0.6.1
[official]: https://github.com/iDescriptor/iDescriptor/blob/v0.6.2/README.md
[i-cargo]: https://github.com/iDescriptor/iDescriptor/blob/v0.6.2/Cargo.toml#L1-L4
[o-release]: https://github.com/dogs1231992/OrchardBridge/releases/tag/v2.2026.09.19
[orchard]: https://github.com/dogs1231992/OrchardBridge/blob/8277297ef783c02bd62f32955b8c3e77a8ecb8ca/README.md
[ob-device]: https://github.com/dogs1231992/OrchardBridge/blob/8277297ef783c02bd62f32955b8c3e77a8ecb8ca/core/device_manager.py
[ob-backup]: https://github.com/dogs1231992/OrchardBridge/blob/8277297ef783c02bd62f32955b8c3e77a8ecb8ca/core/backup_manager.py
[ob-report]: https://github.com/dogs1231992/OrchardBridge/blob/8277297ef783c02bd62f32955b8c3e77a8ecb8ca/gui/app.py#L2284-L2331
[o-req]: https://github.com/dogs1231992/OrchardBridge/blob/8277297ef783c02bd62f32955b8c3e77a8ecb8ca/requirements.txt
[a-connection]: https://usercenter3.i4.cn/article/10601.html
[a-backup]: https://www.i4.cn/news_detail_10436.html
[a-view]: https://m.i4.cn/article/14250.html
[a-duplicate]: https://m.i4.cn/article/37848.html
[a-verify]: https://helper.i4.cn/news_detail_12259.html
[afc]: https://github.com/doronz88/pymobiledevice3/blob/v11.15.5/pymobiledevice3/services/afc.py
[lockdown]: https://github.com/doronz88/pymobiledevice3/blob/v11.15.5/pymobiledevice3/lockdown.py
[p-diag]: https://github.com/doronz88/pymobiledevice3/blob/v11.15.5/pymobiledevice3/services/diagnostics.py
[p-backup]: https://github.com/doronz88/pymobiledevice3/blob/v11.15.5/pymobiledevice3/services/mobilebackup2.py
[p-license]: https://github.com/doronz88/pymobiledevice3/blob/v11.15.5/pyproject.toml
[live]: https://developer.apple.com/documentation/avfoundation/avcapturephotosettings/livephotomoviemetadata

[im-contacts]: https://imazing.com/guides/how-to-transfer-iphone-ipad-or-ipod-touch-contacts-to-your-mac-or-pc-computer
[im-convert]: https://imazing.com/guides/how-to-convert-heic-to-jpeg
[xn-convert]: https://www.xnview.com/en/how-to-batch-convert-and-batch-process/
[ph-contacts]: https://github.com/momenbasel/Phosphor/blob/263f4ab3d65310c16d89619f07395976077e8e4f/Sources/Phosphor/Services/ContactsExtractor.swift
[ph-browser]: https://github.com/momenbasel/Phosphor/blob/263f4ab3d65310c16d89619f07395976077e8e4f/Sources/Phosphor/Views/Backup/BackupBrowserView.swift
[ph-license]: https://github.com/momenbasel/Phosphor/blob/263f4ab3d65310c16d89619f07395976077e8e4f/LICENSE
[afv-db]: https://github.com/gokhanozgezer/applefileviewer/blob/a7b31302c1eebef6e96b41277517ad4ba6ab4381/src/main/modules/contacts/contactsDb.ts
[afv-list]: https://github.com/gokhanozgezer/applefileviewer/blob/a7b31302c1eebef6e96b41277517ad4ba6ab4381/src/main/modules/contacts/listContacts.ts
[afv-ui]: https://github.com/gokhanozgezer/applefileviewer/blob/a7b31302c1eebef6e96b41277517ad4ba6ab4381/src/renderer/routes/contacts/ContactsRoute.tsx
[afv-license]: https://github.com/gokhanozgezer/applefileviewer/blob/a7b31302c1eebef6e96b41277517ad4ba6ab4381/LICENSE
[heif-api]: https://github.com/strukturag/libheif/blob/v1.23.7/libheif/api/libheif/heif_context.h
[heif-readme]: https://github.com/strukturag/libheif/blob/v1.23.7/README.md
[heif-license]: https://github.com/strukturag/libheif/blob/v1.23.7/COPYING
[hig-search]: https://developer.apple.com/design/human-interface-guidelines/searching
[hig-feedback]: https://developer.apple.com/design/human-interface-guidelines/feedback

[usb-view]: https://github.com/microsoft/Windows-driver-samples/blob/main/usb/usbview/enum.c
[usb-ex]: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/usbioctl/ns-usbioctl-_usb_node_connection_information_ex
[usb-ex-v2]: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/usbioctl/ni-usbioctl-ioctl_usb_get_node_connection_information_ex_v2
[usb-flags]: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/usbioctl/ns-usbioctl-_usb_node_connection_information_ex_v2_flags
[usb-descriptor]: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/usbioctl/ni-usbioctl-ioctl_usb_get_descriptor_from_node_connection
[idesc-gallery]: https://idescriptor.com/gallery/
[im-photos]: https://imazing.com/guides/how-to-manage-and-transfer-photos-between-iphone-ipad-and-computer
[afv-albums]: https://github.com/gokhanozgezer/applefileviewer/blob/a7b31302c1eebef6e96b41277517ad4ba6ab4381/src/main/modules/photos/albumSchema.ts
[afv-photo-db]: https://github.com/gokhanozgezer/applefileviewer/blob/a7b31302c1eebef6e96b41277517ad4ba6ab4381/src/main/modules/photos/photosDb.ts
[afv-messages]: https://github.com/gokhanozgezer/applefileviewer/blob/a7b31302c1eebef6e96b41277517ad4ba6ab4381/src/main/modules/messages/messagesDb.ts
[a-photos]: https://www.i4.cn/news_detail_10721.html
[a-device]: https://m.i4.cn/article/12259.html
[a-hardware]: https://www.i4.cn/news_detail_29723.html
[a-sections]: https://www.i4.cn/news_detail_10190.html
[a-files]: https://helper.i4.cn/news_detail_12258.html
[hig-collections]: https://developer.apple.com/design/human-interface-guidelines/collections

[apple-encrypted]: https://support.apple.com/en-gb/108353
[afv-notes]: https://github.com/gokhanozgezer/applefileviewer/blob/a7b31302c1eebef6e96b41277517ad4ba6ab4381/src/main/modules/notes/listNotes.ts
