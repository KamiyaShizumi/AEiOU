// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";
import { BackupAlbumBrowser } from "./BackupAlbumBrowser.tsx";

export function BackupAlbums() {
  const { locale, t } = useI18n();
  const labels = workflowCopy(locale).backupAlbums;
  const [token, setToken] = useState<string>();
  const [opening, setOpening] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [feedback, setFeedback] = useState<string>();
  const mounted = useRef(false);

  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  useEffect(() => () => {
    if (token) void invoke("close_plain_backup_library", { token }).catch(() => {});
  }, [token]);

  async function open() {
    setOpening(true);
    setFeedback(undefined);
    try {
      const chosen = await invoke<string | null>("open_plain_backup_library", { simplifiedChinese: locale === "zh-CN" });
      if (chosen && mounted.current) setToken(chosen);
      else if (chosen) void invoke("close_plain_backup_library", { token: chosen }).catch(() => {});
    } catch (reason) {
      if (mounted.current) setFeedback(reason === "encrypted" ? t.backups.inspection.encrypted : labels.failed);
    } finally {
      if (mounted.current) setOpening(false);
    }
  }

  return (
    <section className="section-block" aria-label={labels.title} aria-busy={opening}>
      <h2 className="section-heading">{labels.title}</h2>
      <p className="page-sub">{labels.help}</p>
      <Button variant="quiet" disabled={opening || exporting} onClick={() => void open()}>{labels.open}</Button>
      <p className="page-sub" role="status">{opening ? labels.loading : feedback}</p>
      {token && <BackupAlbumBrowser key={token} token={token} encrypted={false}
        disabled={opening} onBusyChange={setExporting} />}
    </section>
  );
}
