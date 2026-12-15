// SPDX-License-Identifier: GPL-3.0-or-later

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";
import { contractVersion } from "../shared/frontend/contract.ts";

const frontendDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(frontendDir, "..");

function getUtcIsoWeek(date: Date): string {
  const utc = new Date(Date.UTC(date.getUTCFullYear(), date.getUTCMonth(), date.getUTCDate()));
  const dayNum = utc.getUTCDay() || 7;
  utc.setUTCDate(utc.getUTCDate() + 4 - dayNum);
  const yearStart = new Date(Date.UTC(utc.getUTCFullYear(), 0, 1));
  const week = Math.ceil(((utc.getTime() - yearStart.getTime()) / 86400000 + 1) / 7);
  return `${utc.getUTCFullYear()}.${String(week).padStart(2, "0")}`;
}

function getGitCommit(): string {
  try {
    return execFileSync("git", ["rev-parse", "--short=12", "HEAD"], {
      cwd: repoRoot,
      encoding: "utf8",
      timeout: 5000,
    }).trim();
  } catch {
    return "unavailable";
  }
}

interface DependencyRecord {
  readonly name: string;
  readonly version: string;
  readonly license: string;
}

function readDependencies(): DependencyRecord[] {
  const pkgNames = ["react", "react-dom", "vite", "@vitejs/plugin-react", "typescript", "@tauri-apps/api"];
  const rootPkg = JSON.parse(fs.readFileSync(path.join(frontendDir, "package.json"), "utf8")) as {
    dependencies?: Record<string, string>;
    devDependencies?: Record<string, string>;
  };

  return pkgNames.map((name) => {
    const manifestPath = path.join(frontendDir, "node_modules", ...name.split("/"), "package.json");
    try {
      const pkg = JSON.parse(fs.readFileSync(manifestPath, "utf8")) as {
        version?: string;
        license?: string;
      };
      return {
        name,
        version: pkg.version ?? rootPkg.dependencies?.[name] ?? rootPkg.devDependencies?.[name] ?? "unknown",
        license: pkg.license ?? "unknown",
      };
    } catch {
      return {
        name,
        version: rootPkg.dependencies?.[name] ?? rootPkg.devDependencies?.[name] ?? "unknown",
        license: "unknown",
      };
    }
  });
}

function createBuildInfo(mode: string) {
  if (mode === "desktop") {
    const input = process.env.AEIOU_BUILD_INFO;
    if (!input) throw new Error("Build AEiOU desktop with python -m scripts.build_desktop");
    const metadata = JSON.parse(input);
    return {
      version: metadata.version,
      utcIsoWeek: metadata.utc_iso_week,
      builtAtUtc: metadata.built_at_utc,
      gitCommit: metadata.git_commit,
      buildTarget: "Windows x64 / Tauri / WebView2",
      contractVersion,
      dependencies: readDependencies(),
    };
  }
  const now = new Date();
  return {
    version: `${JSON.parse(fs.readFileSync(path.join(repoRoot, "src-tauri", "tauri.conf.json"), "utf8")).version}.000`,
    utcIsoWeek: getUtcIsoWeek(now),
    builtAtUtc: now.toISOString().replace(/\.\d{3}Z$/, "Z"),
    gitCommit: getGitCommit(),
    buildTarget: "Browser",
    contractVersion,
    dependencies: readDependencies(),
  };
}

export default defineConfig(({ mode }) => ({
  base: "./",
  plugins: [react()],
  define: {
    __AEIOU_BUILD_INFO__: JSON.stringify(createBuildInfo(mode)),
  },
  server: {
    host: "127.0.0.1",
    port: 5173,
    fs: {
      allow: [".."],
    },
  },
  test: {
    environment: "jsdom",
    setupFiles: ["./src/test/setup.ts"],
    globals: false,
  },
}));
