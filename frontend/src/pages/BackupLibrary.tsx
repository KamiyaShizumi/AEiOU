// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { useI18n } from "../i18n/context.tsx";
import { Button } from "../ui/Button.tsx";

type Category = "all" | "documents" | "camera" | "other" | "voice_memos";
type Mode = "selected" | "matched" | "category" | "all";
type Filter = { query: string; category: Category };
type Scope = { kind: "selected"; ids: string[] } | { kind: "matched"; filter: Filter }
  | { kind: "category"; category: Category } | { kind: "all" };
type Row = { id: string; domain: string; path: string; safe: boolean };
type Page = { entries: Row[]; total: number; number: number; size: number };
type Preview = { row: Row; bytes: number | null; text: string | null; image: number[] | null; status: "readable" | "corrupt" | "unsupported" | "missing" };
type Status = "saved" | "skipped" | "missing" | "corrupt" | "unsupported" | "failed";
type Item = { id: string; status: Status };
type Progress = Record<Status, number> & { total: number; done: number; cancelled: boolean };
type Event = { progress: Progress; items: Item[] };

const categories: Category[] = ["all", "documents", "camera", "other"];
const modes: Mode[] = ["selected", "matched", "category", "all"];
const statuses: Status[] = ["saved", "skipped", "missing", "corrupt", "unsupported", "failed"];

export function voiceMemoTitle(chinese: boolean) { return chinese ? "语音备忘录" : "Voice Memos"; }

function voiceStrings(chinese: boolean) {
  return chinese ? {
    search: "搜索录音文件名", empty: "这份备份的清单里没有可列出的录音。",
    help: "按备份清单中的录音文件名显示。只保存在 iCloud 的录音可能不在备份中。",
    listen: "试听", exportOne: "导出原件…", loading: "正在读取录音…",
    missing: "备份中缺少此录音原件。", tooLarge: "录音超过 16 MiB，可导出后播放。",
    damaged: "无法播放此录音。原件可能损坏，或 Windows 不支持此音频格式。",
    unavailable: "无法读取录音。请确认备份仍然打开。",
  } : {
    search: "Search recording filenames", empty: "This backup manifest has no recordings to list.",
    help: "Recordings use the filenames in the backup manifest. iCloud-only recordings may be absent.",
    listen: "Listen", exportOne: "Export original…", loading: "Reading the recording…",
    missing: "The original recording is missing from the backup.",
    tooLarge: "This recording exceeds 16 MiB. Export it to play it.",
    damaged: "Couldn't play this recording. The original may be damaged or the format unavailable on Windows.",
    unavailable: "Couldn't read the recording. Check that the backup is still open.",
  };
}

function strings(chinese: boolean) {
  return chinese ? {
    search: "搜索整个备份", category: "文件分类", categoryName: { all: "全部", documents: "文档", camera: "相机原件", other: "其他", voice_memos: "语音备忘录" },
    range: "导出范围", scope: { selected: "已勾选", matched: "全部筛选结果", category: "整个当前分类", all: "整份备份" },
    select: "选择", domain: "数据域", path: "相对路径", result: "导出结果", preview: "预览", back: "上一页", next: "下一页",
    locate: (start: number, end: number, total: number) => `第 ${start}–${end} 项，共 ${total} 项`,
    selection: (count: number) => `已勾选 ${count} 项`, clear: "清除勾选",
    noRows: "没有匹配的普通文件。", searching: "正在查询备份清单…", preflight: "预检导出", preflighting: "正在统计导出范围…",
    verify: (name: string, count: number) => `${name}共有 ${count} 项，包含写入时可能发现的缺失、损坏或不支持的原件。`,
    layout: "按数据域和原相对路径保存。已有的目标文件会跳过。",
    choose: "选择目录并导出…", cancel: "取消导出", cancelledPicker: "已取消目录选择。",
    cancelled: "已取消导出。已完整保存的文件会保留。", stopping: "正在取消…",
    working: "正在选择目录或导出备份原件…", done: "导出处理已结束。", retry: "重新预检同一范围",
    step: (done: number, total: number) => `已处理 ${done} / ${total} 项`, close: "关闭预览",
    counts: { saved: "已保存", skipped: "跳过已有项", missing: "缺失", corrupt: "损坏", unsupported: "不支持", failed: "写入失败" },
    noRenderer: "此文件只显示基本信息，支持的原件可导出。", bytes: "字节",
    unavailable: "无法完成备份操作，请重试。", invalidTarget: "请选择备份目录之外的可写本地目录。",
  } : {
    search: "Search entire backup", category: "File category", categoryName: { all: "All", documents: "Documents", camera: "Camera originals", other: "Other", voice_memos: "Voice Memos" },
    range: "Export scope", scope: { selected: "Selected files", matched: "All search results", category: "Entire current category", all: "Entire backup" },
    select: "Select", domain: "Domain", path: "Relative path", result: "Export result", preview: "Preview", back: "Previous page", next: "Next page",
    locate: (start: number, end: number, total: number) => `${start}–${end} of ${total} items`,
    selection: (count: number) => `${count} selected`, clear: "Clear selection",
    noRows: "No matching regular files.", searching: "Searching the backup manifest…", preflight: "Review export", preflighting: "Counting files in the export scope…",
    verify: (name: string, count: number) => `${name}: ${count} items, including files that may be missing, damaged, or unsupported.`,
    layout: "Files keep their domain and relative path. Existing targets will be skipped.",
    choose: "Choose folder and export…", cancel: "Cancel export", cancelledPicker: "Folder selection cancelled.",
    cancelled: "Export cancelled. Completed files were kept.", stopping: "Cancelling…",
    working: "Choosing a folder or exporting backup originals…", done: "Export processing finished.", retry: "Review the same scope again",
    step: (done: number, total: number) => `${done} of ${total} processed`, close: "Close preview",
    counts: { saved: "Saved", skipped: "Skipped existing", missing: "Missing", corrupt: "Damaged", unsupported: "Unsupported", failed: "Write failed" },
    noRenderer: "Basic information is available. Supported originals can be exported.", bytes: "bytes",
    unavailable: "Couldn't complete the backup operation. Try again.", invalidTarget: "Choose a writable local folder outside the backup.",
  };
}

export function BackupLibrary({ token, encrypted, tableLabel, disabled, onBusyChange, singleSave, voice = false }: {
  token: string; encrypted: boolean; tableLabel: string; disabled: boolean; onBusyChange: (busy: boolean) => void;
  voice?: boolean;
  singleSave?: { label: string; available: (row: Row) => boolean; action: (row: Row) => void };
}) {
  const { locale } = useI18n();
  const s = strings(locale === "zh-CN");
  const v = voiceStrings(locale === "zh-CN");
  const [chosenCategory, setCategory] = useState<Category>("all");
  const category = voice ? "voice_memos" : chosenCategory;
  const [query, setQuery] = useState("");
  const [number, setNumber] = useState(0);
  const [page, setPage] = useState<Page>();
  const [searching, setSearching] = useState(true);
  const [selection, setSelection] = useState<Set<string>>(() => new Set());
  const [mode, setMode] = useState<Mode>("selected");
  const [review, setReview] = useState<{ scope: Scope; mode: Mode; count: number }>();
  const [working, setWorking] = useState<"review" | "export" | "preview">();
  const [stopping, setStopping] = useState(false);
  const [progress, setProgress] = useState<Progress>();
  const [message, setMessage] = useState<string>();
  const [preview, setPreview] = useState<Preview>();
  const [recording, setRecording] = useState<Row>();
  const [image, setImage] = useState<string>();
  useEffect(() => {
    if (!preview?.image) { setImage(undefined); return; }
    const url = URL.createObjectURL(new Blob([Uint8Array.from(preview.image)], { type: "image/png" }));
    setImage(url);
    return () => URL.revokeObjectURL(url);
  }, [preview]);
  const marks = useRef(new Map<string, Status>());
  const [, redraw] = useState(0);
  const current = useRef<string | undefined>(undefined);
  const filter = { query, category };
  const locked = disabled || working !== undefined;
  const stop = (operation: string) => invoke("cancel_backup_batch", { operation }).catch(() => {});

  useEffect(() => () => {
    if (current.current) void stop(current.current);
    current.current = undefined;
    marks.current.clear();
  }, []);

  useEffect(() => {
    if (locked) return;
    let stale = false;
    let pending: ReturnType<typeof setTimeout>;
    setSearching(true);
    async function fetchPage() {
      try {
        const data = await invoke<Page>("backup_library_page", { token, encrypted, filter: { query, category }, number });
        if (!stale) { setPage(data); setSearching(false); }
      } catch (error) {
        if (stale) return;
        if (error === "busy") pending = setTimeout(() => void fetchPage(), 160);
        else { setPage(undefined); setSearching(false); setMessage(s.unavailable); }
      }
    }
    pending = setTimeout(() => void fetchPage(), 170);
    return () => { stale = true; clearTimeout(pending); };
  }, [token, encrypted, query, category, number, disabled]); // Export owns the backend slot until it finishes.

  function scope(): Scope {
    switch (mode) {
      case "matched": return { kind: "matched", filter };
      case "category": return { kind: "category", category };
      case "all": return { kind: "all" };
      case "selected": return { kind: "selected", ids: [...selection] };
    }
  }

  async function preflight(repeat = false) {
    const requested = repeat && review ? review.scope : scope();
    const currentMode = repeat && review ? review.mode : mode;
    setWorking("review");
    setMessage(undefined);
    try {
      const count = await invoke<number>("backup_library_count", { token, encrypted, scope: requested });
      setReview({ scope: requested, mode: currentMode, count });
    } catch {
      setReview(undefined);
      setMessage(s.unavailable);
    } finally { setWorking(undefined); }
  }

  async function showPreview(id: string) {
    setWorking("preview");
    setPreview(undefined);
    setMessage(undefined);
    try {
      setPreview(await invoke<Preview>("preview_backup_original", { token, encrypted, id }));
    } catch { setMessage(s.unavailable); }
    finally { setWorking(undefined); }
  }

  async function run(requested = review?.scope) {
    if (!requested || locked || current.current) return;
    const operation = crypto.randomUUID();
    current.current = operation;
    setWorking("export");
    onBusyChange(true);
    setMessage(undefined);
    setProgress(undefined);
    marks.current.clear();
    setStopping(false);
    const events = new Channel<Event>();
    events.onmessage = event => {
      if (current.current !== operation) return;
      for (const item of event.items) marks.current.set(item.id, item.status);
      redraw(value => value + 1);
      setProgress(event.progress);
    };
    try {
      const result = await invoke<Progress | null>("export_backup_library", {
        token, encrypted, operation, scope: requested, simplifiedChinese: locale === "zh-CN", events,
      });
      if (current.current !== operation) return;
      if (result) { setProgress(result); setMessage(result.cancelled ? s.cancelled : s.done); }
      else setMessage(s.cancelledPicker);
    } catch (error) {
      if (current.current === operation) setMessage(error === "invalid_destination" ? s.invalidTarget : s.unavailable);
    } finally {
      if (current.current === operation) {
        current.current = undefined;
        setWorking(undefined);
        onBusyChange(false);
      }
    }
  }

  function invalidateReview() { setReview(undefined); }

  return (
    <div>
      <div className="filter-row">
        {!voice && <select className="input" aria-label={s.category} value={category} disabled={locked}
          onChange={event => { setCategory(event.currentTarget.value as Category); setNumber(0); invalidateReview(); }}>
          {categories.map(key => <option key={key} value={key}>{s.categoryName[key]}</option>)}
        </select>}
        <input className="input" type="search" aria-label={voice ? v.search : s.search}
          placeholder={voice ? v.search : s.search} maxLength={160}
          value={query} disabled={locked} onChange={event => { setQuery(event.currentTarget.value); setNumber(0); invalidateReview(); }} />
      </div>
      <p className="page-sub" role="status">{searching ? s.searching : page?.total
        ? s.locate(page.number * page.size + 1, page.number * page.size + page.entries.length, page.total)
        : voice ? v.empty : s.noRows}</p>
      {recording && (
        <VoicePreview key={recording.id} row={recording} token={token} encrypted={encrypted}
          onClose={() => setRecording(undefined)} />
      )}
      {page?.entries.length ? (
        <div style={{ overflow: "auto", maxHeight: "22rem" }}>
          <table className="data-table" aria-label={tableLabel}>
            <thead><tr><th scope="col">{s.select}</th><th scope="col">{s.domain}</th><th scope="col">{s.path}</th><th scope="col">{s.result}</th></tr></thead>
            <tbody>{page.entries.map(row => {
              const state = marks.current.get(row.id);
              return (
                <tr key={row.id}>
                  <td><input type="checkbox" aria-label={`${s.select} ${row.path}`} checked={selection.has(row.id)}
                    disabled={locked || searching || !row.safe} onChange={event => {
                      const marked = event.currentTarget.checked;
                      setSelection(selected => { const update = new Set(selected); if (marked) update.add(row.id); else update.delete(row.id); return update; });
                      invalidateReview();
                    }} /></td>
                  <td style={{ overflowWrap: "anywhere" }}>{row.domain || "—"}</td>
                  <td style={{ overflowWrap: "anywhere" }}>{row.path || "—"}
                    <div className="filter-row">
                      <Button size="sm" variant="quiet" aria-label={`${voice ? v.listen : s.preview} ${row.path}`}
                        disabled={locked || searching || (voice && !row.safe)}
                        onClick={() => voice ? setRecording(row) : void showPreview(row.id)}>{voice ? v.listen : s.preview}</Button>
                      {voice && <Button size="sm" variant="quiet" aria-label={`${v.exportOne} ${row.path}`}
                        disabled={locked || searching || !row.safe}
                        onClick={() => { invalidateReview(); void run({ kind: "selected", ids: [row.id] }); }}>
                        {v.exportOne}
                      </Button>}
                    </div>
                  </td>
                  <td>{state ? s.counts[state] : row.safe ? "—" : s.counts.unsupported}</td>
                </tr>
              );
            })}</tbody>
          </table>
        </div>
      ) : null}
      <div className="filter-row">
        <Button size="sm" variant="quiet" disabled={locked || searching || !page?.number}
          onClick={() => setNumber(value => value - 1)}>{s.back}</Button>
        <Button size="sm" variant="quiet" disabled={locked || searching || !page || (page.number + 1) * page.size >= page.total}
          onClick={() => setNumber(value => value + 1)}>{s.next}</Button>
        <span className="page-sub">{s.selection(selection.size)}</span>
        <Button size="sm" variant="quiet" disabled={locked || !selection.size}
          onClick={() => { setSelection(new Set()); invalidateReview(); }}>{s.clear}</Button>
      </div>
      {preview && (
        <section className="section-block" aria-label={s.preview}>
          <h4 style={{ overflowWrap: "anywhere" }}>{preview.row.domain}/{preview.row.path}</h4>
          <Button size="sm" variant="quiet" onClick={() => setPreview(undefined)}>{s.close}</Button>
          {singleSave && singleSave.available(preview.row) && <Button size="sm" variant="quiet" disabled={locked}
            onClick={() => singleSave.action(preview.row)}>{singleSave.label}</Button>}
          <p className="page-sub">{preview.status !== "readable" ? s.counts[preview.status]
            : preview.bytes === null ? s.noRenderer : `${preview.bytes.toLocaleString(locale)} ${s.bytes}`}</p>
          {preview.status === "readable" && (image ? <img src={image} alt={preview.row.path} style={{ maxWidth: "100%", maxHeight: "18rem" }} />
            : preview.text === null ? !preview.image && <p className="page-sub">{s.noRenderer}</p>
            : <pre style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere", maxHeight: "18rem", overflow: "auto" }}>{preview.text}</pre>)}
        </section>
      )}
      <div className="filter-row">
        <select className="input" aria-label={s.range} value={mode} disabled={locked}
          onChange={event => { setMode(event.currentTarget.value as Mode); invalidateReview(); }}>
          {modes.filter(key => !voice || key !== "all").map(key =>
            <option key={key} value={key} disabled={key === "category" && category === "all"}>{s.scope[key]}</option>)}
        </select>
        <Button size="sm" disabled={locked || searching || (mode === "selected" && !selection.size)
          || (mode === "category" && category === "all")} onClick={() => void preflight()}>{s.preflight}</Button>
      </div>
      {review && <div className="section-block">
        <p className="page-sub">{s.verify(s.scope[review.mode], review.count)}</p>
        <p className="page-sub">{s.layout}</p>
        <Button size="sm" disabled={locked || !review.count} onClick={() => void run()}>{s.choose}</Button>
        {progress?.cancelled && <Button size="sm" variant="quiet" disabled={locked}
          onClick={() => void preflight(true)}>{s.retry}</Button>}
      </div>}
      {working === "export" && <div className="filter-row">
        {progress && <progress value={progress.done} max={progress.total || 1} aria-label={s.step(progress.done, progress.total)} />}
        <Button size="sm" variant="quiet" disabled={stopping} onClick={() => {
          if (current.current) { setStopping(true); void stop(current.current); }
        }}>{s.cancel}</Button>
      </div>}
      {progress && <p className="page-sub">{s.step(progress.done, progress.total)} / {statuses.map(status =>
        `${s.counts[status]} ${progress[status]}`).join(" / ")}</p>}
      <p className="page-sub" role="status">{working === "review" ? s.preflighting
        : working === "export" ? (stopping ? s.stopping : s.working) : message}</p>
    </div>
  );
}

export function VoiceMemos({ token, encrypted, disabled, onBusyChange }: {
  token: string; encrypted: boolean; disabled: boolean; onBusyChange: (busy: boolean) => void;
}) {
  const { locale } = useI18n();
  const chinese = locale === "zh-CN";
  const title = voiceMemoTitle(chinese);
  return (
    <section className="section-block" aria-label={title}>
      <h3 className="section-heading">{title}</h3>
      <p className="page-sub">{voiceStrings(chinese).help}</p>
      <BackupLibrary key={token} token={token} encrypted={encrypted} tableLabel={title} disabled={disabled}
        onBusyChange={onBusyChange} voice />
    </section>
  );
}

function VoicePreview({ row, token, encrypted, onClose }: {
  row: Row; token: string; encrypted: boolean; onClose: () => void;
}) {
  const { locale } = useI18n();
  const chinese = locale === "zh-CN";
  const labels = voiceStrings(chinese);
  const [url, setUrl] = useState<string>();
  const [failure, setFailure] = useState<"tooLarge" | "missing" | "damaged" | "unavailable">();
  useEffect(() => {
    let stale = false;
    let ownedUrl: string | undefined;
    void invoke<ArrayBuffer>("read_backup_voice_memo", { token, encrypted, id: row.id }).then(bytes => {
      if (stale) return;
      ownedUrl = URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type: "audio/mp4" }));
      setUrl(ownedUrl);
    }).catch(error => {
      if (stale) return;
      setFailure(error === "too_large" ? "tooLarge" : error === "missing_files" ? "missing"
        : error === "corrupt" ? "damaged" : "unavailable");
    });
    return () => {
      stale = true;
      if (ownedUrl) URL.revokeObjectURL(ownedUrl);
    };
  }, [token, encrypted, row.id]);
  return (
    <section className="section-block" aria-label={labels.listen}>
      <div className="filter-row">
        <strong>{row.path.split("/").at(-1)}</strong>
        <Button size="sm" variant="quiet" onClick={onClose}>{strings(chinese).close}</Button>
      </div>
      {url && !failure && <audio controls preload="metadata" src={url} aria-label={row.path}
        onError={() => setFailure("damaged")} />}
      <p className="page-sub" role="status">{failure ? labels[failure] : !url ? labels.loading : undefined}</p>
    </section>
  );
}
