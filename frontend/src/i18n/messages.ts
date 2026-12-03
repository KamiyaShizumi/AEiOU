// SPDX-License-Identifier: GPL-3.0-or-later

import type {
  BackendErrorCode,
  BackupMode,
  BackupState,
  DeviceSnapshot,
  Measurement,
  MeasurementKind,
} from "../../../shared/frontend/contract.ts";
import type { AppleServiceState } from "../backend/desktop.ts";

export type Locale = "zh-CN" | "en";

export interface Messages {
  readonly app: {
    readonly name: string;
    readonly tagline: string;
    readonly offlineBadge: string;
    readonly sourceSimulated: string;
    readonly sourceNative: string;
    readonly toggleSimulation: string;
    readonly skipToMain: string;
    readonly statusContract: string;
    readonly statusDevices: string;
    readonly statusActiveTasks: string;
    readonly copyFailed: string;
  };
  readonly desktop: {
    readonly status: Record<"loading" | "unavailable", string>;
    readonly connection: Record<"checking" | "service_unavailable" | "unavailable", string>;
    readonly refresh: string;
    readonly refreshing: string;
    readonly connectHelp: string;
    readonly trustHelp: string;
    readonly serviceLabel: string;
    readonly appleService: Record<AppleServiceState, string>;
    readonly openLinkFailed: string;
  };
  readonly nav: {
    readonly devicesSection: string;
    readonly workspaceSection: string;
    readonly overview: string;
    readonly diagnostics: string;
    readonly backups: string;
    readonly settings: string;
    readonly about: string;
  };
  readonly simulation: {
    readonly label: string;
    readonly scenario: string;
    readonly scenarios: {
      readonly ready: string;
      readonly empty: string;
      readonly trust_required: string;
      readonly disconnected: string;
    };
    readonly playback: string;
    readonly playbackAuto: string;
    readonly playbackManual: string;
    readonly advanceStep: string;
    readonly connect: string;
    readonly disconnect: string;
  };
  readonly device: {
    readonly noDevicesTitle: string;
    readonly noDevicesBody: string;
    readonly unknownModel: string;
    readonly osPrefix: string;
    readonly osUnavailable: string;
    readonly activeTaskBadge: string;
    readonly connection: Record<DeviceSnapshot["connection"], string>;
    readonly trust: Record<DeviceSnapshot["trust"], string>;
    readonly trustPromptTitle: string;
    readonly trustPromptBody: string;
    readonly disconnectedBannerTitle: string;
    readonly disconnectedBannerBody: string;
    readonly idLabel: string;
    readonly connectionLabel: string;
    readonly trustLabel: string;
    readonly backupCapabilitiesLabel: string;
    readonly noCapabilities: string;
    readonly disabledReason: {
      readonly noDevice: string;
      readonly disconnected: string;
      readonly trustRequired: string;
      readonly taskInProgress: string;
    };
  };
  readonly overview: {
    readonly title: string;
    readonly subtitle: string;
    readonly deviceSummaryTitle: string;
    readonly powerQuickTitle: string;
    readonly latestBackupTitle: string;
    readonly noBackupYet: string;
    readonly openDiagnostics: string;
    readonly openBackups: string;
    readonly startFullBackup: string;
    readonly startIncrementalBackup: string;
  };
  readonly diagnostics: {
    readonly title: string;
    readonly subtitle: string;
    readonly powerMatrixTitle: string;
    readonly powerPathGroupTitle: string;
    readonly powerProtocolGroupTitle: string;
    readonly batteryAndLinkTitle: string;
    readonly powerDisciplineNote: string;
    readonly rawInspectorTitle: string;
    readonly matchCount: string;
    readonly searchPlaceholder: string;
    readonly filterAll: string;
    readonly emptyFilterTitle: string;
    readonly resetFilters: string;
    readonly copyJson: string;
    readonly copiedJson: string;
    readonly copyRow: string;
    readonly copiedRow: string;
    readonly noMeasurements: string;
    readonly statusLabels: Record<Measurement["status"], string>;
    readonly stalePrefix: string;
    readonly unavailableText: string;
    readonly columns: {
      readonly kind: string;
      readonly label: string;
      readonly status: string;
      readonly rawValue: string;
      readonly parsed: string;
      readonly unit: string;
      readonly actions: string;
    };
    readonly metrics: Record<
      MeasurementKind,
      {
        readonly label: string;
        readonly unit: string;
        readonly note: string;
      }
    >;
  };
  readonly backups: {
    readonly title: string;
    readonly subtitle: string;
    readonly commandDeckTitle: string;
    readonly targetDirectoryLabel: string;
    readonly chooseDirectory: string;
    readonly fullBackup: string;
    readonly incrementalBackup: string;
    readonly modeLabels: Record<BackupMode, string>;
    readonly stateLabels: Record<BackupState, string>;
    readonly pipelineTitle: string;
    readonly activeAndHistoryTitle: string;
    readonly noTasks: string;
    readonly totalUnknown: string;
    readonly cancelAction: string;
    readonly cancelConfirmTitle: string;
    readonly cancelConfirmBody: string;
    readonly cancelConfirmAction: string;
    readonly keepRunningAction: string;
    readonly cancelLockedHint: string;
    readonly cancelling: string;
    readonly bytesTransferred: string;
    readonly transferRate: string;
    readonly taskDevice: string;
    readonly statusLabel: string;
    readonly dismissError: string;
    readonly errors: Record<BackendErrorCode, string>;
  };
  readonly settings: {
    readonly title: string;
    readonly subtitle: string;
    readonly appearanceTitle: string;
    readonly languageLabel: string;
    readonly languageDesc: string;
    readonly themeLabel: string;
    readonly themeDesc: string;
    readonly themes: {
      readonly light: string;
      readonly dark: string;
      readonly system: string;
    };
    readonly privacyTitle: string;
    readonly privacyDesc: string;
    readonly storageTitle: string;
    readonly storageDesc: string;
    readonly dataRootLabel: string;
    readonly backupDirLabel: string;
    readonly changeBackupDir: string;
    readonly cleanableCacheLabel: string;
    readonly cleanableCacheItems: string;
    readonly protectedBackupsLabel: string;
    readonly protectedBackupsValue: string;
    readonly protectedBackupsNote: string;
    readonly storageBarCleanable: string;
    readonly storageBarProtected: string;
    readonly cleanCacheBtn: string;
    readonly cleanCacheConfirmTitle: string;
    readonly cleanCacheConfirmBody: string;
    readonly cleanCacheConfirmAction: string;
    readonly cacheCleanedToast: string;
  };
  readonly about: {
    readonly title: string;
    readonly subtitle: string;
    readonly iconAlt: string;
    readonly versionLabel: string;
    readonly developerLabel: string;
    readonly licenseLabel: string;
    readonly viewLicense: string;
    readonly licenseModalTitle: string;
    readonly close: string;
    readonly buildInfoTitle: string;
    readonly buildFields: {
      readonly version: string;
      readonly isoWeek: string;
      readonly builtAtUtc: string;
      readonly gitCommit: string;
      readonly contractVersion: string;
      readonly backendSource: string;
      readonly buildTarget: string;
    };
    readonly copyDiagnostics: string;
    readonly copiedDiagnostics: string;
    readonly dependenciesTitle: string;
    readonly depName: string;
    readonly depVersion: string;
    readonly depLicense: string;
  };
  readonly directoryPicker: {
    readonly title: string;
    readonly subtitle: string;
    readonly pathInputLabel: string;
    readonly breadcrumbsLabel: string;
    readonly upLevel: string;
    readonly searchPlaceholder: string;
    readonly simulatedBadge: string;
    readonly rootPortableName: string;
    readonly rootExternalName: string;
    readonly subfolderCount: string;
    readonly leafFolder: string;
    readonly readOnlyTag: string;
    readonly readOnlyWarning: string;
    readonly confirm: string;
    readonly cancel: string;
    readonly emptyFolder: string;
  };
  readonly common: {
    readonly cancel: string;
    readonly confirm: string;
    readonly close: string;
    readonly dismiss: string;
    readonly selectPlaceholder: string;
  };
}

export const messages: Record<Locale, Messages> = {
  "zh-CN": {
    app: {
      name: "AEiOU",
      tagline: "开源本地 iOS / iPadOS 设备管理、备份恢复与供电诊断",
      offlineBadge: "离线运行",
      sourceSimulated: "模拟数据",
      sourceNative: "原生后端",
      toggleSimulation: "展开或收起开发模拟控制台",
      skipToMain: "跳至主内容区",
      statusContract: "契约",
      statusDevices: "已连接设备",
      statusActiveTasks: "活动任务",
      copyFailed: "复制失败，请重试。",
    },
    desktop: {
      status: {
        loading: "正在连接桌面服务",
        unavailable: "桌面服务暂不可用",
      },
      connection: { checking: "正在查找 USB 设备", service_unavailable: "Apple 移动设备服务不可用", unavailable: "暂时无法查找 USB 设备" },
      refresh: "刷新设备",
      refreshing: "正在刷新",
      connectHelp: "用 USB 连接 iPhone 或 iPad。Apple 移动设备服务的状态可在设置中查看。",
      trustHelp: "解锁设备，在 Apple Devices 或 iTunes 中完成信任，然后刷新设备。",
      serviceLabel: "Apple 移动设备服务",
      appleService: {
        running: "正在运行",
        stopped: "已停止",
        missing: "未安装",
        transitioning: "状态正在变化",
        unavailable: "无法读取状态",
      },
      openLinkFailed: "无法打开浏览器，请重试。",
    },
    nav: {
      devicesSection: "已发现设备",
      workspaceSection: "工作区",
      overview: "设备概览",
      diagnostics: "诊断与供电",
      backups: "备份管理",
      settings: "设置与存储",
      about: "关于 AEiOU",
    },
    simulation: {
      label: "开发模拟控制台",
      scenario: "场景",
      scenarios: {
        ready: "多设备（已信任 + 待信任）",
        empty: "无设备",
        trust_required: "仅待信任设备",
        disconnected: "已断开（过期读数）",
      },
      playback: "任务步进",
      playbackAuto: "自动 (450ms)",
      playbackManual: "手动",
      advanceStep: "步进一次",
      connect: "模拟重连",
      disconnect: "模拟断开",
    },
    device: {
      noDevicesTitle: "未检测到已连接的 iOS / iPadOS 设备",
      noDevicesBody: "请使用 USB 数据线将 iPhone 或 iPad 连接到电脑。",
      unknownModel: "未识别型号",
      osPrefix: "系统版本",
      osUnavailable: "系统版本不可用",
      activeTaskBadge: "备份中",
      connection: {
        connected: "已连接",
        disconnected: "已断开",
      },
      trust: {
        unknown: "信任未知",
        trust_required: "等待设备信任",
        locked: "设备已锁定",
        trusted: "已信任",
      },
      trustPromptTitle: "请在设备上确认信任此电脑",
      trustPromptBody:
        "请解锁设备并在屏幕上点按“信任”，如有提示请输入锁屏密码，随后即可读取诊断信息或开始备份。",
      disconnectedBannerTitle: "设备已断开连接",
      disconnectedBannerBody:
        "当前显示的是断开前记录的最后读数，重新连接设备后将自动更新。",
      idLabel: "设备标识",
      connectionLabel: "连接状态",
      trustLabel: "信任状态",
      backupCapabilitiesLabel: "可用备份模式",
      noCapabilities: "当前不可用",
      disabledReason: {
        noDevice: "连接设备后即可开始备份。",
        disconnected: "设备已断开，重新连接后可开始备份。",
        trustRequired: "请在设备上信任此电脑后再开始备份。",
        taskInProgress: "当前设备正在执行备份任务。",
      },
    },
    overview: {
      title: "设备概览",
      subtitle: "查看当前选中设备的连接状态、供电摘要与最近备份。",
      deviceSummaryTitle: "设备与会话状态",
      powerQuickTitle: "供电与链路摘要",
      latestBackupTitle: "最近备份任务",
      noBackupYet: "尚无备份任务记录。",
      openDiagnostics: "查看完整诊断",
      openBackups: "前往备份管理",
      startFullBackup: "开始完整备份",
      startIncrementalBackup: "开始增量备份",
    },
    diagnostics: {
      title: "诊断与供电",
      subtitle: "查看主机 USB 端口输出、设备输入、PD 协议上限与电池实时功耗。",
      powerMatrixTitle: "供电与功率",
      powerPathGroupTitle: "USB 端口供电",
      powerProtocolGroupTitle: "PD 协议与电池",
      batteryAndLinkTitle: "电池电量与 USB 链路",
      powerDisciplineNote:
        "各项供电与协议参数按测量位置分别展示；未获取到的读数记为“不可用”。",
      rawInspectorTitle: "原始诊断字段",
      matchCount: "匹配",
      searchPlaceholder: "按指标名称或字段键筛选...",
      filterAll: "全部状态",
      emptyFilterTitle: "没有符合当前筛选条件的诊断字段",
      resetFilters: "重置筛选",
      copyJson: "复制诊断 JSON",
      copiedJson: "已复制诊断 JSON",
      copyRow: "复制字段",
      copiedRow: "已复制字段值",
      noMeasurements: "暂无诊断数据。在设备上信任此电脑后将自动读取。",
      statusLabels: {
        available: "可用",
        stale: "已过期",
        unavailable: "不可用",
      },
      stalePrefix: "上次读数",
      unavailableText: "不可用",
      columns: {
        kind: "字段键",
        label: "指标名称",
        status: "状态",
        rawValue: "原始值",
        parsed: "当前值",
        unit: "单位",
        actions: "操作",
      },
      metrics: {
        usb_port_output_power_w: {
          label: "电脑 USB 端口实际输出功率",
          unit: "W",
          note: "主机 USB 端口侧的实测输出功率。",
        },
        usb_device_input_power_w: {
          label: "设备端 USB 实际输入功率",
          unit: "W",
          note: "设备端口侧接收到的实测输入功率（含线损差异）。",
        },
        usb_pd_negotiated_limit_w: {
          label: "USB PD 协商上限",
          unit: "W",
          note: "当前 USB / PD 协议协商的供电功率上限。",
        },
        battery_net_power_w: {
          label: "电池净充放电功率",
          unit: "W",
          note: "电池实时净充放电功率（不含整机功耗，0 W 表示收支平衡）。",
        },
        battery_level_percent: {
          label: "电池电量",
          unit: "%",
          note: "设备报告的当前电池电量百分比。",
        },
        usb_link_speed_mbps: {
          label: "USB 链路协商速率",
          unit: "Mbps",
          note: "当前 USB 链路协商的数据传输速率。",
        },
      },
    },
    backups: {
      title: "备份管理",
      subtitle: "创建本地完整或增量备份，并实时查看进度与校验状态。",
      commandDeckTitle: "创建备份",
      targetDirectoryLabel: "备份目标目录",
      chooseDirectory: "选择目录",
      fullBackup: "完整备份",
      incrementalBackup: "增量备份",
      modeLabels: {
        full: "完整备份",
        incremental: "增量备份",
      },
      stateLabels: {
        preparing: "准备中",
        transferring: "传输中",
        committing: "安全提交",
        verifying: "校验中",
        completed: "已完成",
        cancelled: "已取消",
        failed: "失败",
      },
      pipelineTitle: "生命周期阶段",
      activeAndHistoryTitle: "任务队列与记录",
      noTasks: "尚无备份任务。选择已信任设备即可开始完整或增量备份。",
      totalUnknown: "总量未知",
      cancelAction: "取消任务",
      cancelConfirmTitle: "确认取消备份任务",
      cancelConfirmBody: "将中止当前正在进行的备份，此前已完成的备份不受影响。",
      cancelConfirmAction: "确认取消",
      keepRunningAction: "继续运行",
      cancelLockedHint: "正在提交与校验，暂不可取消",
      cancelling: "正在取消",
      bytesTransferred: "已传输",
      transferRate: "瞬时速率",
      taskDevice: "目标设备",
      statusLabel: "状态",
      dismissError: "关闭提示",
      errors: {
        backend_unavailable: "后端服务暂不可用。",
        device_not_found: "未找到目标设备。",
        device_disconnected: "设备已断开连接。",
        device_locked: "解锁设备后重试。",
        trust_required: "请先在设备上确认信任此电脑。",
        operation_unavailable: "当前设备不支持所选备份模式。",
        task_in_progress: "该设备已有正在进行的备份任务。",
        task_not_found: "未找到指定的备份任务。",
        task_not_cancellable: "当前阶段暂不支持取消任务。",
        backup_base_missing: "完成一次完整备份后即可使用增量备份。",
        backup_encrypted: "此设备已启用加密备份，当前版本暂无法校验加密备份。",
        backup_invalid: "备份未通过目录或清单校验。",
        backup_failed: "设备备份未完成。",
        storage_unavailable: "无法写入备份目录，请检查目录权限和磁盘空间。",
      },
    },
    settings: {
      title: "设置与存储",
      subtitle: "配置界面语言、外观主题与本地存储目录。",
      appearanceTitle: "语言与外观",
      languageLabel: "界面语言",
      languageDesc: "一键切换简体中文与英文。",
      themeLabel: "外观主题",
      themeDesc: "在浅色、深色或跟随系统之间切换。",
      themes: {
        light: "浅色",
        dark: "深色",
        system: "跟随系统",
      },
      privacyTitle: "本地运行模式",
      privacyDesc: "所有设备通信、诊断与备份均在本地离线完成，数据保留在你的电脑上。",
      storageTitle: "便携式存储与缓存",
      storageDesc: "配置、日志与备份默认保存在应用根目录，方便整体迁移。",
      dataRootLabel: "默认数据根目录",
      backupDirLabel: "当前备份保存目录",
      changeBackupDir: "更改目录",
      cleanableCacheLabel: "可清理缓存",
      cleanableCacheItems: "缩略图缓存 8.2 MB + 过期临时文件 4.2 MB",
      protectedBackupsLabel: "备份与恢复数据",
      protectedBackupsValue: "已验证备份、恢复索引与设置",
      protectedBackupsNote:
        "缓存清理仅移除可重建的缩略图和临时文件，不会影响已保存的备份与设置。",
      storageBarCleanable: "可清理缓存",
      storageBarProtected: "受保护数据",
      cleanCacheBtn: "清理非必要缓存",
      cleanCacheConfirmTitle: "确认清理非必要缓存",
      cleanCacheConfirmBody:
        "将移除缩略图缓存（8.2 MB）和过期临时文件（4.2 MB），共释放 12.4 MB 空间。已保存的备份与设置不受影响。",
      cleanCacheConfirmAction: "确认清理",
      cacheCleanedToast: "已清理 12.4 MB 缓存",
    },
    about: {
      title: "关于 AEiOU",
      subtitle: "版本信息、开源许可与第三方组件声明。",
      iconAlt: "AEiOU 应用图标",
      versionLabel: "软件版本与编译周",
      developerLabel: "开发者",
      licenseLabel: "开源许可证",
      viewLicense: "查看 GPLv3 许可证全文",
      licenseModalTitle: "GNU 通用公共许可证 第 3 版 (GPL-3.0-or-later)",
      close: "关闭",
      buildInfoTitle: "构建与运行信息",
      buildFields: {
        version: "四段版本号",
        isoWeek: "UTC 编译周",
        builtAtUtc: "UTC 编译时间",
        gitCommit: "Git 提交",
        contractVersion: "前端契约版本",
        backendSource: "当前后端来源",
        buildTarget: "目标环境",
      },
      copyDiagnostics: "复制诊断信息",
      copiedDiagnostics: "已复制诊断信息",
      dependenciesTitle: "主要前端依赖声明",
      depName: "组件",
      depVersion: "版本",
      depLicense: "许可证",
    },
    directoryPicker: {
      title: "选择目录",
      subtitle: "输入路径或浏览下方文件夹以选择目标位置",
      pathInputLabel: "目录路径",
      breadcrumbsLabel: "路径面包屑",
      upLevel: "返回上级",
      searchPlaceholder: "筛选当前文件夹...",
      simulatedBadge: "模拟目录",
      rootPortableName: "AEiOU（便携根目录）",
      rootExternalName: "D:/External-Backups（外部 NVMe）",
      subfolderCount: "个子目录",
      leafFolder: "末级目录",
      readOnlyTag: "只读",
      readOnlyWarning: "此文件夹为只读，无法写入备份，请选择其他位置。",
      confirm: "选择此目录",
      cancel: "取消",
      emptyFolder: "此目录下无子文件夹",
    },
    common: {
      cancel: "取消",
      confirm: "确认",
      close: "关闭",
      dismiss: "关闭通知",
      selectPlaceholder: "请选择",
    },
  },
  en: {
    app: {
      name: "AEiOU",
      tagline: "Open-source local iOS / iPadOS backup, restore & power diagnostics",
      offlineBadge: "Offline",
      sourceSimulated: "Simulated",
      sourceNative: "Native",
      toggleSimulation: "Toggle development simulation harness",
      skipToMain: "Skip to main content",
      statusContract: "Contract",
      statusDevices: "Connected devices",
      statusActiveTasks: "Active tasks",
      copyFailed: "Couldn’t copy the information. Try again.",
    },
    desktop: {
      status: {
        loading: "Connecting to the desktop service",
        unavailable: "The desktop service is unavailable",
      },
      connection: { checking: "Looking for USB devices", service_unavailable: "Apple Mobile Device Service is unavailable", unavailable: "USB device discovery is unavailable" },
      refresh: "Refresh devices",
      refreshing: "Refreshing",
      connectHelp: "Connect an iPhone or iPad using USB. Check Apple Mobile Device Service in Settings.",
      trustHelp: "Unlock the device, establish trust in Apple Devices or iTunes, then refresh devices.",
      serviceLabel: "Apple Mobile Device Service",
      appleService: {
        running: "Running",
        stopped: "Stopped",
        missing: "Not installed",
        transitioning: "Changing state",
        unavailable: "Status unavailable",
      },
      openLinkFailed: "Couldn’t open the browser. Try again.",
    },
    nav: {
      devicesSection: "Discovered Devices",
      workspaceSection: "Workspace",
      overview: "Overview",
      diagnostics: "Diagnostics & Power",
      backups: "Backups",
      settings: "Settings & Storage",
      about: "About AEiOU",
    },
    simulation: {
      label: "Simulation Harness",
      scenario: "Scenario",
      scenarios: {
        ready: "Multi-device (Ready)",
        empty: "No devices",
        trust_required: "Trust required",
        disconnected: "Disconnected (Stale)",
      },
      playback: "Task stepping",
      playbackAuto: "Auto (450ms)",
      playbackManual: "Manual",
      advanceStep: "Advance step",
      connect: "Reconnect",
      disconnect: "Disconnect",
    },
    device: {
      noDevicesTitle: "No iOS / iPadOS devices detected",
      noDevicesBody: "Connect an iPhone or iPad to this computer using a USB cable.",
      unknownModel: "Unknown model",
      osPrefix: "OS",
      osUnavailable: "OS version unavailable",
      activeTaskBadge: "Backing up",
      connection: {
        connected: "Connected",
        disconnected: "Disconnected",
      },
      trust: {
        unknown: "Trust unknown",
        trust_required: "Trust required",
        locked: "Device locked",
        trusted: "Trusted",
      },
      trustPromptTitle: "Trust this computer on the device",
      trustPromptBody:
        "Unlock the device, tap Trust on screen, and enter the passcode if prompted to view diagnostics or start a backup.",
      disconnectedBannerTitle: "Device disconnected",
      disconnectedBannerBody:
        "Showing the last readings recorded before disconnect. Values refresh automatically on reconnect.",
      idLabel: "Device ID",
      connectionLabel: "Connection",
      trustLabel: "Trust state",
      backupCapabilitiesLabel: "Available backup modes",
      noCapabilities: "Unavailable",
      disabledReason: {
        noDevice: "Connect a device to start a backup.",
        disconnected: "Device is disconnected. Reconnect to start a backup.",
        trustRequired: "Trust this computer on the device before starting a backup.",
        taskInProgress: "A backup task is already running on this device.",
      },
    },
    overview: {
      title: "Device Overview",
      subtitle: "Connection status, power summary, and recent backups for the selected device.",
      deviceSummaryTitle: "Device & Session State",
      powerQuickTitle: "Power & Link Summary",
      latestBackupTitle: "Latest Backup Task",
      noBackupYet: "No backup tasks recorded yet.",
      openDiagnostics: "Open full diagnostics",
      openBackups: "Manage backups",
      startFullBackup: "Start Full Backup",
      startIncrementalBackup: "Start Incremental Backup",
    },
    diagnostics: {
      title: "Diagnostics & Power",
      subtitle: "Inspect host USB output, device input, PD limit, and live battery draw.",
      powerMatrixTitle: "Power & Charging",
      powerPathGroupTitle: "USB Port Power",
      powerProtocolGroupTitle: "PD Limit & Battery",
      batteryAndLinkTitle: "Battery & USB Link",
      powerDisciplineNote:
        "Power and protocol readings are shown separately by measurement point; unreadable sensors are marked Unavailable.",
      rawInspectorTitle: "Raw Diagnostic Fields",
      matchCount: "Showing",
      searchPlaceholder: "Filter by label or field key...",
      filterAll: "All statuses",
      emptyFilterTitle: "No diagnostic fields match the current filters",
      resetFilters: "Reset filters",
      copyJson: "Copy diagnostic JSON",
      copiedJson: "Copied diagnostic JSON",
      copyRow: "Copy",
      copiedRow: "Copied field value",
      noMeasurements: "No diagnostic readings yet. Readings appear once the device is trusted.",
      statusLabels: {
        available: "Available",
        stale: "Stale",
        unavailable: "Unavailable",
      },
      stalePrefix: "Last reading",
      unavailableText: "Unavailable",
      columns: {
        kind: "Field key",
        label: "Metric",
        status: "Status",
        rawValue: "Raw value",
        parsed: "Value",
        unit: "Unit",
        actions: "Action",
      },
      metrics: {
        usb_port_output_power_w: {
          label: "Host USB Port Output Power",
          unit: "W",
          note: "Measured power output at the host USB port.",
        },
        usb_device_input_power_w: {
          label: "Device USB Input Power",
          unit: "W",
          note: "Measured input power arriving at the device port (reflects cable loss).",
        },
        usb_pd_negotiated_limit_w: {
          label: "USB PD Negotiated Limit",
          unit: "W",
          note: "Maximum power limit negotiated over USB / PD.",
        },
        battery_net_power_w: {
          label: "Battery Net Power",
          unit: "W",
          note: "Net battery charge/discharge power excluding system load (0 W when balanced).",
        },
        battery_level_percent: {
          label: "Battery Level",
          unit: "%",
          note: "Current battery charge percentage reported by the device.",
        },
        usb_link_speed_mbps: {
          label: "USB Link Speed",
          unit: "Mbps",
          note: "Negotiated USB link data rate.",
        },
      },
    },
    backups: {
      title: "Backups",
      subtitle: "Create local full or incremental backups and track transfer and verification progress.",
      commandDeckTitle: "New Backup",
      targetDirectoryLabel: "Target backup directory",
      chooseDirectory: "Choose folder",
      fullBackup: "Full Backup",
      incrementalBackup: "Incremental Backup",
      modeLabels: {
        full: "Full",
        incremental: "Incremental",
      },
      stateLabels: {
        preparing: "Preparing",
        transferring: "Transferring",
        committing: "Committing",
        verifying: "Verifying",
        completed: "Completed",
        cancelled: "Cancelled",
        failed: "Failed",
      },
      pipelineTitle: "Lifecycle stages",
      activeAndHistoryTitle: "Task queue & history",
      noTasks: "No backup tasks yet. Select a trusted device to start a full or incremental backup.",
      totalUnknown: "Total size unknown",
      cancelAction: "Cancel task",
      cancelConfirmTitle: "Cancel backup task?",
      cancelConfirmBody:
        "Stops the in-progress backup. Previously completed backups remain intact.",
      cancelConfirmAction: "Cancel backup",
      keepRunningAction: "Keep running",
      cancelLockedHint: "Finalizing backup",
      cancelling: "Cancelling",
      bytesTransferred: "Transferred",
      transferRate: "Throughput",
      taskDevice: "Device",
      statusLabel: "Status",
      dismissError: "Dismiss",
      errors: {
        backend_unavailable: "Backend service is currently unavailable.",
        device_not_found: "Target device was not found.",
        device_disconnected: "Device disconnected.",
        device_locked: "Unlock the device and try again.",
        trust_required: "Trust this computer on the device first.",
        operation_unavailable: "Selected backup mode is unavailable for this device.",
        task_in_progress: "A backup task is already running on this device.",
        task_not_found: "Backup task was not found.",
        task_not_cancellable: "Task cannot be cancelled at this stage.",
        backup_base_missing: "Complete a full backup to enable incremental backups.",
        backup_encrypted: "The device uses encrypted backups. This build cannot verify them yet.",
        backup_invalid: "Backup verification failed for the directory or manifest.",
        backup_failed: "Device backup did not finish.",
        storage_unavailable: "Couldn’t write the backup. Check folder access and free space.",
      },
    },
    settings: {
      title: "Settings & Storage",
      subtitle: "Configure language, theme, and local storage directories.",
      appearanceTitle: "Language & Appearance",
      languageLabel: "Interface language",
      languageDesc: "Instant switch between Simplified Chinese and English.",
      themeLabel: "Theme",
      themeDesc: "Choose Light, Dark, or follow the operating system.",
      themes: {
        light: "Light",
        dark: "Dark",
        system: "System",
      },
      privacyTitle: "Local-Only Operation",
      privacyDesc:
        "Device access, diagnostics, and backups run locally offline; all data stays on your computer.",
      storageTitle: "Portable Storage & Cache",
      storageDesc:
        "Settings, logs, and backups are stored under the application folder for easy portability.",
      dataRootLabel: "Default data root",
      backupDirLabel: "Active backup directory",
      changeBackupDir: "Change folder",
      cleanableCacheLabel: "Cleanable cache",
      cleanableCacheItems: "Thumbnails 8.2 MB + expired temp 4.2 MB",
      protectedBackupsLabel: "Backups & recovery data",
      protectedBackupsValue: "Verified backups, indexes & settings",
      protectedBackupsNote:
        "Cache cleanup removes only rebuildable thumbnails and temp files; saved backups and settings stay intact.",
      storageBarCleanable: "Cleanable cache",
      storageBarProtected: "Protected data",
      cleanCacheBtn: "Clean non-essential cache",
      cleanCacheConfirmTitle: "Clean non-essential cache?",
      cleanCacheConfirmBody:
        "Removes thumbnail cache (8.2 MB) and expired temp files (4.2 MB), freeing 12.4 MB. Saved backups and settings are untouched.",
      cleanCacheConfirmAction: "Clean cache",
      cacheCleanedToast: "Cleared 12.4 MB of cache",
    },
    about: {
      title: "About AEiOU",
      subtitle: "Version details, open-source license, and third-party notices.",
      iconAlt: "AEiOU application icon",
      versionLabel: "Version & build week",
      developerLabel: "Developer",
      licenseLabel: "License",
      viewLicense: "View full GPLv3 license",
      licenseModalTitle: "GNU General Public License v3.0 (GPL-3.0-or-later)",
      close: "Close",
      buildInfoTitle: "Build & Runtime Info",
      buildFields: {
        version: "Four-part version",
        isoWeek: "UTC ISO build week",
        builtAtUtc: "Built at (UTC)",
        gitCommit: "Git commit",
        contractVersion: "Contract version",
        backendSource: "Active backend source",
        buildTarget: "Target environment",
      },
      copyDiagnostics: "Copy diagnostic info",
      copiedDiagnostics: "Copied diagnostic info",
      dependenciesTitle: "Frontend Dependency Notices",
      depName: "Package",
      depVersion: "Version",
      depLicense: "License",
    },
    directoryPicker: {
      title: "Select Directory",
      subtitle: "Enter a path or browse folders below to pick a destination",
      pathInputLabel: "Directory path",
      breadcrumbsLabel: "Directory breadcrumbs",
      upLevel: "Up",
      searchPlaceholder: "Filter folders...",
      simulatedBadge: "Simulated",
      rootPortableName: "AEiOU (Portable Root)",
      rootExternalName: "D:/External-Backups (External NVMe)",
      subfolderCount: "subfolders",
      leafFolder: "Leaf folder",
      readOnlyTag: "Read-only",
      readOnlyWarning: "This folder is read-only. Choose a writable folder instead.",
      confirm: "Select folder",
      cancel: "Cancel",
      emptyFolder: "No subfolders in this directory",
    },
    common: {
      cancel: "Cancel",
      confirm: "Confirm",
      close: "Close",
      dismiss: "Dismiss notification",
      selectPlaceholder: "Select",
    },
  },
};
