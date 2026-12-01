// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useMemo, useState, type KeyboardEvent } from "react";
import { useBackendSnapshot } from "../../backend/context.tsx";
import { useI18n } from "../../i18n/context.tsx";
import { FolderIcon } from "../Icons.tsx";
import { Button } from "./Button.tsx";
import { Dialog } from "./Dialog.tsx";

interface FolderNode {
  readonly path: string;
  readonly labelKey?: "rootPortableName" | "rootExternalName";
  readonly name: string;
  readonly readOnly?: boolean;
  readonly children: readonly FolderNode[];
}

const SIMULATED_TREE: readonly FolderNode[] = [
  {
    path: "AEiOU",
    labelKey: "rootPortableName",
    name: "AEiOU",
    children: [
      {
        path: "AEiOU/data",
        name: "data",
        children: [
          { path: "AEiOU/data/backups", name: "backups", children: [] },
          { path: "AEiOU/data/diagnostics", name: "diagnostics", children: [] },
          { path: "AEiOU/data/exports", name: "exports", children: [] },
        ],
      },
      {
        path: "AEiOU/resources",
        name: "resources",
        readOnly: true,
        children: [],
      },
    ],
  },
  {
    path: "D:/External-Backups",
    labelKey: "rootExternalName",
    name: "D:/External-Backups",
    children: [
      { path: "D:/External-Backups/iOS-Archive", name: "iOS-Archive", children: [] },
      {
        path: "D:/External-Backups/ReadOnly-Snapshot",
        name: "ReadOnly-Snapshot",
        readOnly: true,
        children: [],
      },
    ],
  },
];

function findNodeByPath(nodes: readonly FolderNode[], target: string): FolderNode | undefined {
  for (const node of nodes) {
    if (node.path === target) return node;
    const nested = findNodeByPath(node.children, target);
    if (nested) return nested;
  }
  return undefined;
}

function getParentPath(pathValue: string): string {
  const normalized = pathValue.trim().replace(/\/+$/, "");
  if (!normalized || normalized === "AEiOU" || normalized === "D:/External-Backups") {
    return "";
  }
  const idx = normalized.lastIndexOf("/");
  return idx <= 0 ? "" : normalized.slice(0, idx);
}

export function DirectoryPickerDialog({
  open,
  initialPath,
  onSelect,
  onClose,
}: {
  readonly open: boolean;
  readonly initialPath: string;
  readonly onSelect: (path: string) => void;
  readonly onClose: () => void;
}) {
  const snapshot = useBackendSnapshot();
  const { t } = useI18n();
  const [currentPath, setCurrentPath] = useState(initialPath);
  const [filter, setFilter] = useState("");
  const [focusedIdx, setFocusedIdx] = useState(0);

  useEffect(() => {
    if (open) {
      setCurrentPath(initialPath);
      setFilter("");
      setFocusedIdx(0);
    }
  }, [open, initialPath]);

  const activeNode = useMemo(() => findNodeByPath(SIMULATED_TREE, currentPath), [currentPath]);

  const getDisplayName = (node: FolderNode): string =>
    node.labelKey ? t.directoryPicker[node.labelKey] : node.name;

  const visibleFolders = useMemo(() => {
    const base = activeNode ? activeNode.children : SIMULATED_TREE;
    const query = filter.trim().toLowerCase();
    return query
      ? base.filter((item) => getDisplayName(item).toLowerCase().includes(query))
      : base;
  }, [activeNode, filter, t]);

  useEffect(() => {
    setFocusedIdx(0);
  }, [currentPath, filter]);

  const segments = useMemo(() => {
    const parts = currentPath.split("/").filter(Boolean);
    return parts.map((label, idx) => ({
      label,
      path: parts.slice(0, idx + 1).join("/"),
    }));
  }, [currentPath]);

  const isReadOnly = activeNode?.readOnly === true;
  const parentPath = getParentPath(currentPath);
  const canGoUp = currentPath.trim().length > 0;

  const handleListKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (visibleFolders.length === 0) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setFocusedIdx((prev) => (prev + 1) % visibleFolders.length);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setFocusedIdx((prev) => (prev - 1 + visibleFolders.length) % visibleFolders.length);
    } else if (event.key === "Enter") {
      event.preventDefault();
      const chosen = visibleFolders[focusedIdx];
      if (chosen) setCurrentPath(chosen.path);
    }
  };

  return (
    <Dialog
      open={open}
      title={t.directoryPicker.title}
      onClose={onClose}
      closeLabel={t.directoryPicker.cancel}
      footer={
        <>
          <Button variant="secondary" onClick={onClose}>
            {t.directoryPicker.cancel}
          </Button>
          <Button
            variant="primary"
            disabled={!currentPath.trim() || isReadOnly}
            onClick={() => {
              onSelect(currentPath.trim());
              onClose();
            }}
          >
            {t.directoryPicker.confirm}
          </Button>
        </>
      }
    >
      <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8, flexWrap: "wrap" }}>
          <span style={{ fontSize: 12.5, color: "var(--ink-secondary)" }}>
            {t.directoryPicker.subtitle}
          </span>
          {snapshot.source === "simulated" && (
            <span className="badge badge-sim">{t.directoryPicker.simulatedBadge}</span>
          )}
        </div>

        <label style={{ display: "flex", flexDirection: "column", gap: 5 }}>
          <span style={{ fontSize: 12.5, fontWeight: 600 }}>{t.directoryPicker.pathInputLabel}</span>
          <input
            type="text"
            className="text-input mono"
            placeholder="/"
            value={currentPath}
            onChange={(e) => setCurrentPath(e.target.value)}
          />
        </label>

        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8, flexWrap: "wrap" }}>
          <div className="dir-breadcrumbs" aria-label={t.directoryPicker.breadcrumbsLabel}>
            <Button variant="subtle" size="sm" onClick={() => setCurrentPath("")}>
              /
            </Button>
            {segments.map((seg, idx) => (
              <span key={seg.path} style={{ display: "inline-flex", alignItems: "center", gap: 2 }}>
                {idx > 0 && <span style={{ color: "var(--ink-muted)", fontSize: 12 }}>/</span>}
                <Button
                  variant="subtle"
                  size="sm"
                  onClick={() => setCurrentPath(seg.path)}
                >
                  {seg.label}
                </Button>
              </span>
            ))}
          </div>
          <Button
            variant="secondary"
            size="sm"
            disabled={!canGoUp}
            onClick={() => setCurrentPath(parentPath)}
          >
            {t.directoryPicker.upLevel}
          </Button>
        </div>

        <input
          type="text"
          className="text-input"
          placeholder={t.directoryPicker.searchPlaceholder}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />

        <div
          className="dir-list"
          role="listbox"
          tabIndex={0}
          aria-label={t.directoryPicker.title}
          onKeyDown={handleListKeyDown}
        >
          {visibleFolders.length === 0 ? (
            <div style={{ padding: 14, fontSize: 12.5, color: "var(--ink-muted)" }}>
              {t.directoryPicker.emptyFolder}
            </div>
          ) : (
            visibleFolders.map((folder, idx) => {
              const selected = currentPath === folder.path;
              const active = idx === focusedIdx;
              const childMeta =
                folder.children.length > 0
                  ? `${folder.children.length} ${t.directoryPicker.subfolderCount}`
                  : t.directoryPicker.leafFolder;
              return (
                <button
                  key={folder.path}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  className={[
                    "dir-entry",
                    selected ? "is-selected" : "",
                    active ? "is-active" : "",
                  ]
                    .filter(Boolean)
                    .join(" ")}
                  onMouseEnter={() => setFocusedIdx(idx)}
                  onClick={() => setCurrentPath(folder.path)}
                >
                  <span style={{ display: "inline-flex", alignItems: "center", gap: 8, minWidth: 0 }}>
                    <FolderIcon size={15} />
                    <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                      {getDisplayName(folder)}
                    </span>
                  </span>
                  <span style={{ display: "inline-flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
                    <span style={{ fontSize: 11.5, color: "var(--ink-muted)" }}>{childMeta}</span>
                    {folder.readOnly && (
                      <span className="badge badge-warn">{t.directoryPicker.readOnlyTag}</span>
                    )}
                  </span>
                </button>
              );
            })
          )}
        </div>

        {isReadOnly && (
          <div className="banner banner-warn" role="alert" style={{ padding: "10px 12px", fontSize: 12.5 }}>
            {t.directoryPicker.readOnlyWarning}
          </div>
        )}
      </div>
    </Dialog>
  );
}
