// SPDX-License-Identifier: GPL-3.0-or-later

import { Channel, invoke } from "@tauri-apps/api/core";

export interface PreviewPhoto {
  readonly id: number;
  readonly album: "camera" | "shared";
  readonly name: string;
  readonly bytes: number;
}

export interface PhotoExportResult {
  readonly directory: string;
  readonly files: readonly string[];
}

export const listPreviewPhotos = () => invoke<readonly PreviewPhoto[]>("photo_preview_list");
export const exportPreviewPhotos = (ids: readonly number[]) => invoke<PhotoExportResult>("photo_preview_export", { ids });
export const cancelPreviewExport = () => invoke<void>("photo_preview_cancel");

export interface DeviceMediaIndex {
  readonly scanId: string;
  readonly entries: readonly { readonly folder: string; readonly name: string; readonly bytes: number }[];
  readonly limited: boolean;
}

export const listDevicePhotos = (deviceId: string) => invoke<DeviceMediaIndex>("list_device_photos", { deviceId });

export const readPhotoThumbnail = (deviceId: string, scanId: string, entryId: number, requestId: string) =>
  invoke<ArrayBuffer>("read_photo_thumbnail", { deviceId, scanId, entryId, requestId });

export const cancelPhotoThumbnail = (requestId: string) =>
  invoke<void>("cancel_photo_thumbnail", { requestId });

export interface LivePhotoPair {
  readonly photo: number;
  readonly video: number;
}

export interface LivePhotoCheck {
  readonly entries: readonly (readonly [number, "matched" | "no_match" | "ambiguous" | "insufficient" | "unsupported"])[];
  readonly pairs: readonly LivePhotoPair[];
}

export const checkLivePhotos = (deviceId: string, scanId: string, entries: readonly number[]) =>
  invoke<LivePhotoCheck>("check_live_photos", { deviceId, scanId, entries });

export interface ExportFolder {
  readonly id: string;
  readonly displayPath: string;
}

export const choosePhotoDestination = (deviceId: string, scanId: string, simplifiedChinese: boolean) =>
  invoke<ExportFolder | null>("choose_photo_destination", { deviceId, scanId, simplifiedChinese });

export interface DeviceExportProgress {
  readonly phase: "preparing" | "transferring" | "verifying" | "publishing";
  readonly bytesDone: number;
  readonly totalBytes: number;
  readonly filesDone: number;
  readonly totalFiles: number;
}

interface DeviceExportRequest {
  readonly id: string;
  readonly deviceId: string;
  readonly scanId: string;
  readonly selected: readonly number[];
  readonly destinationId: string;
  readonly pairSelection?: { readonly candidates: readonly number[]; readonly pair: LivePhotoPair };
}

export interface DeviceExportSummary {
  readonly folder: string;
  readonly files: readonly { readonly name: string; readonly bytes: number; readonly sha256: string }[];
}

export function exportDevicePhotos(request: DeviceExportRequest, onProgress: (progress: DeviceExportProgress) => void) {
  const progress = new Channel<DeviceExportProgress>(onProgress);
  return invoke<DeviceExportSummary>("export_device_photos", { request, progress });
}

export const cancelDeviceExport = (id: string) => invoke<void>("cancel_device_photo_export", { id });
