# AEiOU Phase 0 原型接口

## 前端接口 0.5.0

[TypeScript 契约](../shared/frontend/contract.ts) 用于前端，包含设备、诊断、设备详情与存储容量、备份任务和类型化错误。[开发入口](DEVELOPMENT.md) 包含模拟接入与测试，下文记录 CLI 原型格式。

- `getSnapshot()` 返回只读快照。订阅回调通知数据已变更，调用方重新读取快照并在卸载时退订。设备 ID 和任务 ID 按不透明字符串使用。
- `readDeviceDetails(deviceId)` 通过 `AeiouBackend` 返回 `BackendResult<DeviceDetails>`，包含只读 `properties`、`components` 及可选 `storage`（来自 Lockdown `com.apple.disk_usage`，读不到或部分字段缺失时省略）。
- 电量来自 Lockdown 的 `com.apple.mobile.battery / BatteryCurrentCapacity`，有效零值保留。电池详情来自 `IORegistry / AppleSmartBattery` 的 `CycleCount`、`AppleRawBatteryVoltage` 和 `BatteryData` 下的 `DesignCapacity`、`FullChargeCapacity`。容量估算是充满容量除以设计容量后取整。读取不可用、设备未提供有效字段以及部分字段缺失分别显示。诊断 JSON 仅导出指定测量值和电池字段，省略设备及部件序列号。
- `startBackup` 返回是否受理和对应任务，最终结果以快照中的任务状态为准。只有 `completed` 表示验证后的成功。`canCancel` 表示当前能否提交取消请求。
- `totalBytes: null` 表示总量未知。诊断的 `unavailable` 值为 `null`，`stale` 为保留的上次读数。`available` 的 `0` 是有效测量值。USB 端口输出、设备输入、PD 协商上限及电池净功率独立呈现。
- `source: "simulated"` 表示本地开发数据。`source: "native"` 来自桌面后端。命令失败以 `BackendErrorCode` 返回，文案由界面按语言呈现。

## Tauri 桌面入口

`list_device_photos(deviceId)` 返回会话内的 `scanId`、有序文件条目及 `limited`。`choose_photo_destination(deviceId, scanId, simplifiedChinese)` 打开所属窗口的 Windows 文件夹选择器。取消返回 `null`，并保留此前的目录授权。确认后返回 `id` 和供界面显示的 `displayPath`。后端在对话框返回后重新核对设备和最近清单。

`read_photo_thumbnail(deviceId, scanId, entryId, requestId)` 只接受当前设备清单中的序号。点击后使用已信任的 AFC 只读访问 `/DCIM` 普通文件，单次输入最多 6 MiB。原像每边限 8192 像素，合计限 16777216 像素。Windows WIC 支持 JPEG、静态 PNG 和单张 `hvc1` 主图的静态 HEIC。HEIC 在调用解码器前同时核对容器显示尺寸及 HEVC SPS 编码尺寸。输出为最长边 192 像素、至多 160 KiB 的 PNG，省略源元数据。网格、多图 HEIC、视频和动态 PNG 保留占位，可按原件导出。已知的 Windows 解码器缺失返回 `decoder_unavailable`。

`cancel_photo_thumbnail(requestId)` 取消同一请求的设备读取并丢弃预览。系统解码已经开始时，继续占用单个处理名额直至调用返回。界面内存仅保留当前清单最近 12 个预览结果，切换设备或重读清单时释放旧对象 URL，不持久保存缩略图。 [Microsoft WIC HEIF](https://learn.microsoft.com/en-us/windows/win32/wic/heif-codec)

`check_live_photos(deviceId, scanId, entries)` 显式核对最近清单中用户勾选的 2 至 8 个序号。JPEG 读取前 256 KiB 中的 EXIF Apple MakerNote `0x0011`，MOV 通过定位读寻找 `mdta` 的 `com.apple.quicktime.content.identifier`。每个 MOV 至多检查 40 个外层原子头，最多读取 128 KiB 的元数据原子，跳过媒体数据。整批核对含连接在内限时 12 秒，持有现有设备访问锁。相同的规范 UUID 必须在核对范围内恰好出现于一张 JPEG 和一个 MOV。结果只返回条目序号、状态与配对，资产标识留在后端。 [Apple Live Photo 元数据](https://developer.apple.com/documentation/avfoundation/avcapturephotosettings/livephotomoviemetadata) / [QuickTime 元数据](https://developer.apple.com/documentation/quicktime-file-format/metadata_atoms_and_types) / [ExifTool 13.30 Apple 字段](https://github.com/exiftool/exiftool/blob/13.30/lib/Image/ExifTool/Apple.pm#L109-L116)

`export_device_photos` 的可选 `pairSelection` 传入原核对序号和选中的一对。提交前再次核对原候选，然后读取两个经 SHA-256 比对的本地暂存副本，确认标识仍匹配。两个原件及校验清单一起发布到独立目录。失败或取消时清理暂存区。独立文件仍可按普通流程导出。

Live Photo 核对支持 JPEG 和采用 HEVC 品牌的 HEIC。HEIC 的 EXIF 项必须以 `cdsc` 指向 `pitm` 指定的主图，由 `iinf` 识别类型，再按 `iloc` 读取，复用 Apple MakerNote `0x0011` 的解析。每个文件最多扫描 40 个外层原子头，读取至多 128 KiB 的 `meta` 和合计 128 KiB 的独立 EXIF 数据，接受最多四个本地段。外部数据引用、歧义、多份匹配元数据和越界结构均无法确认。 [Nokia HEIF 示例](https://github.com/nokiatech/heif/blob/master/srcs/examples/example.cpp#L479-L511)

`export_device_photos` 以设备 ID、最近清单 ID、所选条目序号和 `destinationId` 定位原件和已授权的目录。Tauri Channel 返回阶段、字节数和文件计数。`cancel_device_photo_export(id)` 请求取消对应任务。前端无需向导出接口传入设备文件路径或本地路径。结果列出新子文件夹名以及各原件的文件名、大小和 SHA-256。

导出使用已信任设备的只读 `/DCIM` AFC 句柄，分块读取并重新核对落盘内容。选择和导出时分别校验目标是否为现存本地目录，拒绝网络路径、设备命名空间、重解析目录和保留名称。每批独立命名，文件重名时追加序号。`--media-export-audit` 仅接合成 AFC 响应，并把目标限制在隔离模式的合成导出目录内。

桌面构建按 `desktop` 模式打包。`desktop_status` 读取 Windows Apple 移动设备服务状态、WebView2 版本和 EXE 同级的数据目录。`desktop_snapshot` 返回 USB 扫描状态、设备和备份任务，已信任设备可以附带整机序列号。设备编号在一次应用运行中保持稳定。`read_device_details` 按临时设备编号重新核对现有 USB 信任，返回有值的设备属性和部件字段及来源。Pair Record、UDID、证书和原始响应留在后端。复制诊断 JSON 时省略整机和部件序列号。

部件数据使用可用的 IORegistry、MobileGestalt 和 Lockdown 字段。显示屏证书字段只用于提取序列号，部件身份与维修状态不能据此推断。设备拒绝或未返回的字段从常规界面省略。`open_apple_coverage` 仅打开 Apple 官方入口，序列号由用户手动输入。 [libimobiledevice](https://github.com/libimobiledevice/libimobiledevice/blob/master/docs/idevicediagnostics.1) / [pymobiledevice3 诊断实现](https://github.com/doronz88/pymobiledevice3/blob/8c397617c7fe0b70ca84c162a52a1e2e62ae751c/pymobiledevice3/services/diagnostics.py) / [iphone-diagnostics](https://github.com/gotnull/iphone-diagnostics/blob/main/iphone_audit.py) / [Apple 保修查询说明](https://support.apple.com/en-sg/102607)

`begin_backup` 只接收本次运行的设备编号和 `full` 或 `incremental`；`cancel_backup` 接收对应任务 UUID。后端重新识别设备和信任会话，检查加密状态和增量基备份。非加密备份通过 MobileBackup2 写入独立目录，校验设备标识、完成状态、SQLite 清单和数据文件后发布到本地备份历史。设备收到的数据量按会话实际字节统计，包含协议开销，总量和传输速率当前留空。

`inspect_local_backup(taskId)` 只检查用户在备份历史中选中的已归档记录。它重新核对目录和索引标记，再检查 `Status.plist`、`Info.plist`、`Manifest.plist`、SQLite 清单及清单引用的数据文件是否存在。已完成记录的原任务结果保留，当前检查结果单独显示。SQLite 带日志或处于 WAL 模式时返回无法验证。检查范围为目录结构与清单，未计算每个数据文件的内容哈希，也未验证恢复。返回值只含状态。

`browse_backup_manifest(taskId)` 复用已归档记录的结构核验。调用必须由用户选中记录后发起。返回最多 200 条普通文件记录的域及相对路径，超过上限时返回 `limited`。不会返回清单中的文件 ID、序列号或原件内容。

`open_backup_folder(simplifiedChinese)` 由用户在 Windows 原生选择器中指定一个直接包含 `Manifest.db` 的本地备份文件夹。取消返回 `null`。确认后仅检查该目录及清单引用的普通文件，复用已有结构校验与最多 200 条清单记录的返回格式。文件夹可使用不同于原备份标识符的名称。支持结构正常、未加密的快照，未完成、缺少文件及加密分别反馈。路径、标识符和文件正文不进入返回结果，该操作不将外部目录登记为历史任务。

`open_backup_folder` 成功时额外返回仅本次运行有效的选择令牌。`search_backup_folder(token, filter)` 仅接受当前选择的令牌与 `domain`、`path` 两个关键词。搜索前复核同一备份结构，在 SQLite 清单中按字面子串查找，再限制为最多 200 条结果。两个关键词同时提供时须同时匹配。英文字母忽略大小写，其余字符按原样匹配。取消选择保留当前令牌，确认新选择后原令牌失效。

`list_device_apps(deviceId)` 在用户点击「读取应用列表」后，重新确认所选 USB 设备和现有信任会话，再通过 Installation Proxy 的 `Browse` 请求读取用户应用。返回 `bundleId`、可空的 `name` 与可空的 `version`。名称优先使用 `CFBundleDisplayName`，版本优先使用 `CFBundleShortVersionString`，缺失时分别使用设备返回的 `CFBundleName` 与 `CFBundleVersion`。接收范围为 10 秒、128 帧、8 MiB 和 2000 条记录，要求服务返回完成状态。应用路径及设备标识不进入结果。 [libimobiledevice Browse 参考](https://cgit.libimobiledevice.org/libimobiledevice.git/tree/src/installation_proxy.c?id=20d958dfd16cde46b4aec566db85a2c67cfba551#n1080)

`list_device_files(deviceId, segments)` 在用户选择读取或切换目录时解析所选 USB 设备，复用现有的信任会话与标准 `com.apple.afc` 服务。只调用目录列表和条目元数据接口。根路径为服务公开的虚拟根，按段验证每级目录，最多浏览八层、每层检查 80 项，整个调用限时 10 秒。返回普通文件和目录的名称、类型与可空大小，以及限额、跳过标记和仅在本次运行有效的 `scanId`。每次开始读取目录时使前次令牌失效。 [标准 AFC 接口](https://docs.libimobiledevice.org/libimobiledevice/latest/afc_8h.html)

`save_device_file(deviceId, scanId, entryIndex, id, simplifiedChinese)` 只接受最新清单中用户指定的一个普通文件。文件大小须已知且不超过 16 GiB。确认设备的现有信任状态后打开 Windows 原生保存对话框，取消选择返回 `null`。接口无需传入源路径或目标路径。目标仅限正常的本地目录中的新文件，存在同名项时返回 `exists`。

后端复核源目录层级、条目类型、大小及设备提供的 inode 和修改时间。使用标准 AFC 的只读句柄按 256 KiB 分块读取，核对 EOF、暂存内容的长度和 SHA-256，确认后发布。成功返回 `name`、`bytes` 和 `sha256`。`cancel_device_file_save(id)` 中止尚未发布的对应任务。取消确认、中途取消和断连分别反馈。标准 AFC 以路径执行元数据查询和打开，无法把拒绝跟随链接与打开操作合成一个原子请求。前后复核覆盖可观察的重定向和变化。合成模式仅允许向隔离的 `synthetic-exports` 写入。

`read_usb_link(deviceId)` 匹配当前已信任设备的 usbmux ID 与 Windows 集线器枚举的 Apple USB 描述符。返回本次协商速率级别及来源、设备报告的速率级别、当前集线器端口 USB 3.x 能力和 USB-C 标志。匹配不唯一时返回未知，单项未知保留其他可读字段。SuperSpeed 和 SuperSpeedPlus 的标称数字表示已确认级别的下界。 [Microsoft 设备速率能力](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/usbioctl/ns-usbioctl-_usb_node_connection_information_ex_v2_flags) / [Microsoft 端口属性](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/usbioctl/ns-usbioctl-_usb_port_properties)

`read_backup_voice_memo(token, encrypted, id)` 从已打开备份的 `voice_memos` 清单项返回最多 16 MiB 的 M4A 数据。锁定、缺失、损坏与超出试听上限分别反馈。单项和批量导出沿用 `export_backup_library` 的原件复制与校验。

`backup_calendar_page(token, encrypted, filter, page)` 读取已选本地备份的 `HomeDomain/Library/Calendar/Calendar.sqlitedb`。按日历和事件跨度筛选，重复系列按存储的首场计算。日期筛选使用日历事件中可确认的日期。

`export_backup_calendar(token, encrypted, ids, simplifiedChinese)` 将一至 500 个受支持的事件写入用户选择的新 ICS。会话失效、任一选中规则不支持或已有目标文件时停止保存。ICS 只含事件必要字段、用户的标题与描述、生成的 UID。 [RFC 5545](https://www.rfc-editor.org/rfc/rfc5545)

`list_backup_albums(token)` / `list_backup_album_members(token, album)` 从用户已经选择的未加密备份读取已识别的 `Photos.sqlite` 自建相册关系，限 100 个相册、每相册 200 个成员。 `preview_backup_album_member(token, album, member)` 只通过清单访问经过成员关系验证的静态原件，最大输入 6 MiB，复用 WIC 返回 PNG。

`read_backup_notes(token)` 读取选定的未加密备份中受支持的 `NoteStore.sqlite`，返回至多 200 条备忘录索引记录。可用字段为标题、文件夹、修改时间与摘要。独立保护条目的标题、文件夹与摘要不进入响应。当前不解析富文本正文和附件。

`export_backup_album(token, album, members, simplifiedChinese)` 只接受当前备份令牌及所选相册已列出的成员 ID，最多 200 项。原生选择器确认新目标后，按相册成员关系和清单查找原件，逐文件保存并核对 SHA-256。取消返回 `null`。拒绝备份根内或重定向目标目录，不覆盖目标，同名、缺失和失败分项返回。

`save_diagnostic_report(input, simplifiedChinese)` 通过 Windows 原生保存框将当前读数保存为本地 UTF-8 TXT。输入和输出都限定在诊断所需字段，仅附已读取且绑定当前设备的 USB 链路状态、来源及可用能力。序列号、自定义名称、设备 ID 与路径不写入报告，取消返回 `null`，拒绝已有目标。

`read_backup_messages(token)` 从选定备份的 `HomeDomain/Library/SMS/sms.db` 返回最多 300 条纯文本短信或 iMessage，正文单条限 1000 字符，附收发方向和可用时间。与相册共享只读快照边界，拒绝加密、伴随日志及无法识别的数据库。搜索仅作用于已载入正文。

`choose_encrypted_backup(token, simplifiedChinese)` 通过 Windows 原生选择器取得一个本地备份目录。取消返回 `false`。令牌由界面为当前会话生成。 `unlock_encrypted_backup(token, password)` 只在本机使用用户输入的原密码，接受双阶段 KeyBag 与加密 SQLite `Manifest.db`。清单在内存中读取，最多列出 200 条普通文件及可另存状态。 `lock_encrypted_backup(token)` 使令牌失效并清除当前会话。关闭或离开页面时会调用锁定。

`save_encrypted_backup_file(token, row, simplifiedChinese)` 仅接受当前会话中的可另存行序号。支持的原件位于 `HomeDomain/Documents` 或 `CameraRollDomain/Media/DCIM`，限 32 MiB，需有受支持的 MBFile 完整性字段。用户在原生保存框确认新本地文件名后，程序校验长度和备份存储的摘要，再创建目标。取消返回 `null`，拒绝同名及备份内部目标。清单上限为 64 MiB。密码与解密清单无需持久化。类别查看、搜索与多文件导出待做。

`read_backup_contacts(token)` 复用「打开备份文件夹」返回的当前选择令牌。按 `Manifest.db` 中的 HomeDomain 记录读取受支持的 `AddressBook.sqlitedb`。要求未加密快照，拒绝伴随日志和不支持的格式。只返回姓名和组织（最大 2000 条、源库不超过 64 MiB），以及是否截断。搜索在已载入结果中进行。

`convert_local_heic_batch(simplifiedChinese)` 先打开 Windows 原生多选窗口，再选择本地输出目录。一次最多 12 项，逐张复用单图 HEIC 解码。为每项返回源文件名以及新 PNG 文件名、尺寸或失败原因。任一步取消选取返回 `null`。目标文件已存在时保留原文件，其他项继续。

`extract_backup_file(taskId, domain, path, simplifiedChinese)` 仅处理用户在已归档、非加密的备份清单中选择的普通文件。按域和相对路径查找唯一记录，打开 Windows 原生保存对话框。取消返回 `null`，成功只返回新文件名和 SHA-256。后台以只读方式打开源文件，逐块复制，验证目标内容后发布到用户选择的新文件。目标需在可访问的本地目录中，位于备份根目录内、重定向目录及已有文件的请求均拒绝。加密和缺失分别返回 `encrypted` 和 `missing_files`。

照片和视频的搜索、类型筛选与排序在渲染清单时应用。原件导出使用清单中的原始条目标识。清单刷新后重新选择。

`choose_duplicate_folder(activeIds, simplifiedChinese)` 使用 Windows 原生选择器添加一个可读的本地目录。取消返回 `null`，当前选择保留。响应包含目录显示名和本次应用运行内的随机标识。每次可选择最多 8 个目录。

`find_duplicates(folderIds)` 只接收已选择的目录标识。跨所有选定目录检查文件，按大小筛选后用流式 SHA-256 比较。重叠目录只遍历一次，硬链接指向的同一文件只计一次。目录项上限 2000、相对每个所选根最多 16 层、每文件 128 MiB、累计哈希 512 MiB、最多 100 组。跳过重定向或无法安全打开的条目。结果按所选根的索引和相对路径定位文件。

`choose_local_directory(simplifiedChinese)` 由用户打开 Windows 原生文件夹选择器。取消返回 `null`，保留上次选择。确认后返回根目录显示名、会话标识和当前文件夹内容。`browse_local_directory(token, segments)` 仅接受当前会话的选中根及有效的子目录名称。结果包含直接子项的名称、类型、字节数与修改时间，上限每层 500 项和 24 层深度。目录联接、符号链接、网络目录和不可读取条目不进入结果。

`export_local_directory_report(reportId, simplifiedChinese)` 仅接受最近一次成功列出的目录清单标识。原生保存框确认后，向用户选择的新 JSON 文件写入该次列出的条目。取消返回 `null`。报告含起始目录显示名（适用时）、相对层级、名称、类型、字节数、修改时间、条目上限，以及 `truncated` 和 `skippedEntries` 两个状态。修改时间为 Unix 秒，未知值为 `null`。来源文件内容、绝对路径和会话标识不会写入报告。选择其他目录或向上一级后，旧清单标识失效。

`convert_local_heic(simplifiedChinese)` 打开 Windows 原生文件选择器和 PNG 保存对话框。从本地普通文件读取符合范围的静态单主图 HEIC，经 Windows WIC 解码，以 8 位 RGBA 写入全尺寸 PNG。两个对话框均可取消。成功返回文件名和输出像素尺寸。源文件只读，已有目标保留。单图输入限 32 MiB、每边 8192 像素和 16 Mi 像素，支持可核对的非正方形 90／270 度旋转。含 EXIF、辅助图、镜像、裁剪或其他旋转的文件暂未纳入。

连接诊断复用 `desktop_snapshot` 已有的服务和 USB 枚举状态。设备可带 `connectionIssue` 枚举，区分无效响应与状态不可用。手动重新检查走已存在的正常连接刷新入口。复制连接报告包含白名单状态、软件版本和数量。

原生命令仅对主窗口授权。用户点击开发者链接时可调用 `open_developer_profile` 打开固定地址。构建检查使用 `--smoke-test`，用隔离快照验收 IPC 和底栏布局。浏览器入口使用模拟契约。 [Tauri 命令与参数](https://v2.tauri.app/develop/calling-rust/)

### 本地备份批量另存

`export_backup_batch(token, operation, selection, simplifiedChinese)` 使用用户已打开的本地备份会话。输入 `selection` 为 `{ kind: "plain", entries: [{ domain, path }] }` 或 `{ kind: "encrypted", rows: [index] }`。加密行索引指解锁清单的原始顺序。每次最多 20 项。原生选择目录取消返回 `null`。成功启动后返回 `{ items }`，每项按输入顺序返回 `saved`（含落盘文件名和 SHA-256）、`failed`（含错误码）或 `cancelled`。目标不得在源备份内，已有同名文件保留。

`cancel_backup_batch(operation)` 取消匹配的批次。在文件落盘前中止时清除暂存文件。已经通过校验并完成保存的文件保留。加密备份关闭后，进行中的项不能再以旧会话写入。

### 本地备份原件清单和导出

- `open_plain_backup_library(simplifiedChinese)` 打开 Windows 原生目录选择器，返回只读快照令牌，取消返回 `null`。加密路径复用 `choose_encrypted_backup` 和 `unlock_encrypted_backup`。
- `backup_library_page(token, encrypted, filter, number)` 读取匹配的普通文件记录，返回当前页与精确总数。每页最多 200 条，页面编号从零开始。筛选包含数据域、相对路径搜索与分类。以 SQLite 行号的十进制字符串在快照内标识记录。
- `preview_backup_original(token, encrypted, id)` 返回状态和基本信息。有界文本预览、受支持的 JPEG／PNG 缩略图按需生成。其它格式可以导出原件。
- `backup_library_count` 按 `selected`、`matched`、`category`、`all` 四种范围预检。匹配记录总数包含稍后检查出的缺失、损坏或不支持项。
- `export_backup_library(token, encrypted, operation, scope, simplifiedChinese, events)` 由用户经原生选择器确认目标，后台分批 48 项，进度通过 Tauri Channel 发送。成功目标保留数据域和相对路径，已有目标跳过。结果和明文索引仅在操作内存中保留。通过 `cancel_backup_batch(operation)` 取消并可用原范围重试。
- 关闭两种会话分别使用 `close_plain_backup_library` 和 `lock_encrypted_backup`。单文件和旧批次命令仍供既有入口或版本回归使用。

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
