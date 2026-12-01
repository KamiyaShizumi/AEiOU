// SPDX-License-Identifier: GPL-3.0-or-later

/// <reference types="vite/client" />

interface AeiouDependencyInfo {
  readonly name: string;
  readonly version: string;
  readonly license: string;
}

interface AeiouBuildInfo {
  readonly version: string;
  readonly utcIsoWeek: string;
  readonly builtAtUtc: string;
  readonly gitCommit: string;
  readonly buildTarget: string;
  readonly contractVersion: string;
  readonly dependencies: readonly AeiouDependencyInfo[];
}

declare const __AEIOU_BUILD_INFO__: AeiouBuildInfo;

declare module "*?raw" {
  const content: string;
  export default content;
}
