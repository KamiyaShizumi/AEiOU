// SPDX-License-Identifier: GPL-3.0-or-later

import { BackupLibrary, VoiceMemos, voiceMemoTitle } from "./BackupLibrary.tsx";
import { BackupCalendar, calendarTitle } from "./BackupCalendar.tsx";
import { BackupAlbumBrowser } from "./BackupAlbumBrowser.tsx";
import { BackupContacts } from "./BackupContacts.tsx";
import { BackupMessages } from "./BackupMessages.tsx";
import { BackupCalls } from "./BackupCalls.tsx";
import { useEffect, useRef, useState, type FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";

interface Listing { entries: { domain: string; path: string; save: boolean }[]; limited: boolean }
type EncryptedTab = "files" | "albums" | "contacts" | "messages" | "calls" | "voice" | "calendar";

export function EncryptedBackup() {
  const { locale } = useI18n();
  const labels = workflowCopy(locale).encryptedBackup;
  const token = useRef<string | undefined>(undefined);
  const password = useRef<HTMLInputElement>(null);
  const [selected, setSelected] = useState(false);
  const [listing, setListing] = useState<Listing>();
  const [busy, setBusy] = useState<"opening" | "unlocking" | "saving">();
  const [feedback, setFeedback] = useState<string>();
  const [batchBusy, setBatchBusy] = useState(false);
  const [activeTab, setActiveTab] = useState<EncryptedTab>("files");

  function errorMessage(error: unknown) {
    return typeof error === "string" ? labels.errors[error] ?? labels.failed : labels.failed;
  }

  function release() {
    const active = token.current;
    token.current = undefined;
    if (active) void invoke("lock_encrypted_backup", { token: active }).catch(() => {});
  }

  useEffect(() => () => {
    const active = token.current;
    token.current = undefined;
    if (active) void invoke("lock_encrypted_backup", { token: active }).catch(() => {});
  }, []);

  function close() {
    if (password.current) password.current.value = "";
    release();
    setSelected(false);
    setListing(undefined);
    setBusy(undefined);
    setBatchBusy(false);
    setActiveTab("files");
    setFeedback(labels.closed);
  }

  async function choose() {
    if (busy) return;
    const id = crypto.randomUUID();
    token.current = id;
    setBusy("opening");
    setFeedback(undefined);
    try {
      const accepted = await invoke<boolean>("choose_encrypted_backup", { token: id, simplifiedChinese: locale === "zh-CN" });
      if (token.current !== id) return;
      if (accepted) setSelected(true);
      else {
        release();
        setFeedback(labels.cancelled);
      }
    } catch (error) {
      if (token.current !== id) return;
      release();
      setFeedback(errorMessage(error));
    } finally {
      if (token.current === id || token.current === undefined) setBusy(undefined);
    }
  }

  async function unlock(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const id = token.current;
    const field = password.current;
    if (!id || !field || busy) return;
    setBusy("unlocking");
    setFeedback(undefined);
    const request = invoke<Listing>("unlock_encrypted_backup", { token: id, password: field.value });
    field.value = "";
    try {
      const data = await request;
      if (token.current !== id) return;
      setListing(data);
      setFeedback(data.entries.length ? labels.opened : labels.empty);
    } catch (error) {
      if (token.current === id) setFeedback(errorMessage(error));
    } finally {
      if (token.current === id) setBusy(undefined);
    }
  }

  async function save(row: number) {
    const id = token.current;
    if (!id || busy || batchBusy || !listing?.entries[row]?.save) return;
    setBusy("saving");
    setFeedback(undefined);
    try {
      const result = await invoke<string | null>("save_encrypted_backup_file", {
        token: id, row, simplifiedChinese: locale === "zh-CN",
      });
      if (token.current === id) setFeedback(result ? labels.saved(result) : labels.cancelled);
    } catch (error) {
      if (token.current === id) setFeedback(errorMessage(error));
    } finally {
      if (token.current === id) setBusy(undefined);
    }
  }

  return (
    <section className="section-block" aria-label={labels.title} aria-busy={Boolean(busy)}>
      <h3 className="section-heading">{labels.title}</h3>
      {!selected && <Button variant="quiet" disabled={Boolean(busy)} onClick={() => void choose()}>{labels.choose}</Button>}
      {selected && !listing && (
        <form className="filter-row" onSubmit={event => void unlock(event)} autoComplete="off">
          <input className="input" type="password" ref={password} maxLength={256} aria-label={labels.password}
            placeholder={labels.password} disabled={Boolean(busy)} autoComplete="off" required />
          <Button type="submit" disabled={Boolean(busy)}>{labels.unlock}</Button>
          <Button type="button" variant="quiet" onClick={close}>{labels.close}</Button>
        </form>
      )}
      {listing && (
        <>
          <div className="filter-row">
            <Button variant="quiet" onClick={close}>{labels.close}</Button>
            <Button variant={activeTab === "files" ? "primary" : "quiet"} aria-pressed={activeTab === "files"}
              disabled={Boolean(busy) || batchBusy} onClick={() => setActiveTab("files")}>{labels.tabs.files}</Button>
            <Button variant={activeTab === "albums" ? "primary" : "quiet"} aria-pressed={activeTab === "albums"}
              disabled={Boolean(busy) || batchBusy} onClick={() => setActiveTab("albums")}>{labels.tabs.albums}</Button>
            <Button variant={activeTab === "contacts" ? "primary" : "quiet"} aria-pressed={activeTab === "contacts"}
              disabled={Boolean(busy) || batchBusy} onClick={() => setActiveTab("contacts")}>{labels.tabs.contacts}</Button>
            <Button variant={activeTab === "messages" ? "primary" : "quiet"} aria-pressed={activeTab === "messages"}
              disabled={Boolean(busy) || batchBusy} onClick={() => setActiveTab("messages")}>{labels.tabs.messages}</Button>
            <Button variant={activeTab === "calls" ? "primary" : "quiet"} aria-pressed={activeTab === "calls"}
              disabled={Boolean(busy) || batchBusy} onClick={() => setActiveTab("calls")}>{labels.tabs.calls}</Button>
            <Button variant={activeTab === "voice" ? "primary" : "quiet"} aria-pressed={activeTab === "voice"}
              disabled={Boolean(busy) || batchBusy} onClick={() => setActiveTab("voice")}>{voiceMemoTitle(locale === "zh-CN")}</Button>
            <Button variant={activeTab === "calendar" ? "primary" : "quiet"} aria-pressed={activeTab === "calendar"}
              disabled={Boolean(busy) || batchBusy} onClick={() => setActiveTab("calendar")}>{calendarTitle(locale === "zh-CN")}</Button>
          </div>
          <p className="page-sub">{labels.plaintext}</p>
          {token.current && activeTab === "files" && (
            <BackupLibrary key={token.current} token={token.current} encrypted
              disabled={Boolean(busy)} onBusyChange={setBatchBusy} tableLabel={labels.table}
              singleSave={{
                label: labels.save,
                available: row => listing.entries.some(entry => entry.save && entry.domain === row.domain && entry.path === row.path),
                action: row => void save(listing.entries.findIndex(entry => entry.save && entry.domain === row.domain && entry.path === row.path)),
              }} />
          )}
          {token.current && activeTab === "albums" && (
            <BackupAlbumBrowser token={token.current} encrypted disabled={Boolean(busy)} onBusyChange={setBatchBusy} />
          )}
          {token.current && activeTab === "contacts" && (
            <BackupContacts token={token.current} encrypted disabled={Boolean(busy)} onBusyChange={setBatchBusy} />
          )}
          {token.current && activeTab === "messages" && (
            <BackupMessages key={token.current + "enc-messages"} token={token.current} encrypted autoLoad
              disabled={Boolean(busy)} onBusyChange={setBatchBusy} />
          )}
          {token.current && activeTab === "calls" && (
            <BackupCalls key={token.current + "enc-calls"} token={token.current} encrypted autoLoad
              disabled={Boolean(busy)} onBusyChange={setBatchBusy} />
          )}
          {token.current && activeTab === "voice" && (
            <VoiceMemos token={token.current} encrypted disabled={Boolean(busy)} onBusyChange={setBatchBusy} />
          )}
          {token.current && activeTab === "calendar" && (
            <BackupCalendar token={token.current} encrypted disabled={Boolean(busy)} onBusyChange={setBatchBusy} />
          )}
        </>
      )}
      <p className="page-sub" role="status">{busy ? labels[busy] : feedback}</p>
    </section>
  );
}
