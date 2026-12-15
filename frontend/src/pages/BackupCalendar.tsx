// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n/context.tsx";
import { Button } from "../ui/Button.tsx";

type Status = "ready" | "unsupported_time" | "unsupported_recurrence" | "unsupported_text";
type Calendar = { id: string; title: string };
type Row = {
  id: string;
  calendarId: string | null;
  title: string;
  start: string | null;
  end: string | null;
  startZone: string | null;
  endZone: string | null;
  allDay: boolean;
  repeated: boolean;
  status: Status;
};
type Page = { calendars: Calendar[]; events: Row[]; total: number; page: number; pageSize: number };
type Filter = { calendar: string; from: string; to: string };
type Receipt = { name: string; count: number };
const emptyFilter: Filter = { calendar: "", from: "", to: "" };

export function calendarTitle(chinese: boolean) { return chinese ? "备份日历" : "Backup Calendar"; }

function strings(chinese: boolean) {
  return chinese ? {
    filter: "日历", all: "所有日历", unassigned: "无日历名称",
    from: "起始日期", to: "结束日期", apply: "应用筛选", clear: "清除筛选",
    guide: "按备份里的事件日期筛选。重复系列显示首场，全天事件的结束日不计入活动日期。",
    loading: "正在读取日历…", none: "没有符合条件的事件。", untitled: "无标题事件",
    date: "事件时间", event: "事件", actions: "操作", select: "选择",
    allDay: "全天", repeated: "重复", prev: "上一页", next: "下一页",
    found: (from: number, to: number, total: number) => `第 ${from}–${to} 项，共 ${total} 个事件`,
    selected: (count: number) => count > 500 ? `已选择 ${count} 项，每次最多导出 500 项。` : `已选择 ${count} 项`,
    one: "导出 ICS…", selectedExport: "导出所选事件…", export: "正在导出 ICS…",
    saved: (name: string, count: number) => `已保存 ${count} 个事件至 ${name}。`,
    cancelled: "已取消导出。", exists: "同名文件已存在。请选择新文件名。",
    missing: "这份备份没有日历数据库。", damaged: "日历数据库损坏或缺少原件。",
    unsupported: "这份备份的日历格式或数据库附属文件暂不支持。",
    tooLarge: "日历数据库或事件数量超出当前上限。",
    invalidDates: "请选择有效的起止日期，结束日期应不早于起始日期。",
    unsupportedEvent: "所选事件包含无法保留的时间或重复规则。请重新选择。",
    failed: "无法完成日历操作。请确认备份仍然打开。",
    destination: "请选择备份目录以外的本地新 ICS 文件。",
    reasons: {
      unsupported_time: "无法确认事件时间或时区",
      unsupported_recurrence: "暂不支持此重复规则或改期",
      unsupported_text: "事件文字超过导出上限",
    },
  } : {
    filter: "Calendar", all: "All calendars", unassigned: "Unnamed calendar",
    from: "From date", to: "Through date", apply: "Apply filters", clear: "Clear filters",
    guide: "Dates are based on the stored event. A recurring series shows its first occurrence. The end date of an all-day event is exclusive.",
    loading: "Reading calendars…", none: "No events match.", untitled: "Untitled event",
    date: "Event time", event: "Event", actions: "Actions", select: "Select",
    allDay: "All day", repeated: "Repeats", prev: "Previous page", next: "Next page",
    found: (from: number, to: number, total: number) => `${from}–${to} of ${total} events`,
    selected: (count: number) => count > 500 ? `${count} selected. Export up to 500 at a time.` : `${count} selected`,
    one: "Export ICS…", selectedExport: "Export selected events…", export: "Exporting ICS…",
    saved: (name: string, count: number) => `Saved ${count} events to ${name}.`,
    cancelled: "Export cancelled.", exists: "A file with this name already exists. Choose a new name.",
    missing: "This backup has no calendar database.", damaged: "The calendar database is damaged or missing its original.",
    unsupported: "This calendar database format or its sidecars are unsupported.",
    tooLarge: "The calendar database or event count exceeds the current limit.",
    invalidDates: "Choose valid dates, with the end on or after the start.",
    unsupportedEvent: "The selection includes an event time or repeat rule that cannot be preserved. Choose different events.",
    failed: "Couldn't finish the calendar operation. Check that the backup is still open.",
    destination: "Choose a new local ICS file outside the backup.",
    reasons: {
      unsupported_time: "Event time or time zone unavailable",
      unsupported_recurrence: "Repeat rule or rescheduled occurrence unsupported",
      unsupported_text: "Event text exceeds the export limit",
    },
  };
}

export function BackupCalendar({ token, encrypted, disabled, onBusyChange }: {
  readonly token: string;
  readonly encrypted: boolean;
  readonly disabled: boolean;
  readonly onBusyChange: (busy: boolean) => void;
}) {
  const { locale } = useI18n();
  const chinese = locale === "zh-CN";
  const title = calendarTitle(chinese);
  const s = strings(chinese);
  const [draft, setDraft] = useState<Filter>(emptyFilter);
  const [filter, setFilter] = useState<Filter>(emptyFilter);
  const [page, setPage] = useState(0);
  const [data, setData] = useState<Page>();
  const [catalog, setCatalog] = useState<Calendar[]>([]);
  const [loading, setLoading] = useState(true);
  const [exporting, setExporting] = useState(false);
  const [loadError, setLoadError] = useState<unknown>();
  const [selection, setSelection] = useState<Set<string>>(() => new Set());
  const [feedback, setFeedback] = useState<string>();
  const mounted = useRef(false);

  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  useEffect(() => {
    let stale = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    async function load() {
      try {
        const result = await invoke<Page>("backup_calendar_page", {
          token, encrypted, page, filter: {
            calendar: filter.calendar || null, from: filter.from || null, to: filter.to || null,
          },
        });
        if (stale) return;
        setData(result);
        setCatalog(result.calendars);
        setLoading(false);
      } catch (error) {
        if (stale) return;
        if (error === "busy") { timer = setTimeout(() => void load(), 150); return; }
        setLoadError(error);
        setData(undefined);
        setLoading(false);
      }
    }
    void load();
    return () => { stale = true; if (timer) clearTimeout(timer); };
  }, [token, encrypted, page, filter]);

  function updateFilter(value: Filter) {
    setLoading(true);
    setLoadError(undefined);
    setFeedback(undefined);
    setSelection(new Set());
    setPage(0);
    setFilter({ ...value });
  }

  function navigate(number: number) {
    setLoading(true);
    setLoadError(undefined);
    setPage(number);
  }

  async function save(ids: string[]) {
    if (disabled || loading || exporting || !ids.length) return;
    setExporting(true);
    onBusyChange(true);
    setFeedback(undefined);
    try {
      const receipt = await invoke<Receipt | null>("export_backup_calendar", { token, encrypted, ids, simplifiedChinese: chinese });
      if (mounted.current) setFeedback(receipt ? s.saved(receipt.name, receipt.count) : s.cancelled);
    } catch (error) {
      if (mounted.current) setFeedback(error === "exists" ? s.exists : error === "destination" ? s.destination
        : error === "unsupported_event" ? s.unsupportedEvent : s.failed);
    } finally {
      if (mounted.current) { setExporting(false); onBusyChange(false); }
    }
  }

  const locked = disabled || loading || exporting;
  const hint = loadError === "missing" ? s.missing : loadError === "damaged" ? s.damaged
    : loadError === "unsupported" ? s.unsupported : loadError === "too_large" ? s.tooLarge
    : loadError === "invalid_dates" ? s.invalidDates : loadError ? s.failed : undefined;
  const calendars = new Map(catalog.map(calendar => [calendar.id, calendar.title]));

  return (
    <section className="section-block" aria-label={title} aria-busy={loading || exporting}>
      <h3 className="section-heading">{title}</h3>
      <p className="page-sub">{s.guide}</p>
      <form className="filter-row" onSubmit={event => { event.preventDefault(); updateFilter(draft); }}>
        <label>{s.filter} <select className="input" value={draft.calendar} disabled={locked}
          onChange={event => setDraft({ ...draft, calendar: event.currentTarget.value })}>
          <option value="">{s.all}</option>
          {catalog.map(calendar => <option value={calendar.id} key={calendar.id}>{calendar.title || s.unassigned}</option>)}
        </select></label>
        <label>{s.from} <input className="input" type="date" min="1900-01-01" max="9999-12-31"
          value={draft.from} disabled={locked} onChange={event => setDraft({ ...draft, from: event.currentTarget.value })} /></label>
        <label>{s.to} <input className="input" type="date" min="1900-01-01" max="9999-12-31"
          value={draft.to} disabled={locked} onChange={event => setDraft({ ...draft, to: event.currentTarget.value })} /></label>
        <Button size="sm" type="submit" disabled={locked}>{s.apply}</Button>
        <Button size="sm" variant="quiet" type="button" disabled={locked}
          onClick={() => { setDraft(emptyFilter); updateFilter(emptyFilter); }}>{s.clear}</Button>
      </form>
      <p className="page-sub" role="status">{loading ? s.loading : exporting ? s.export : hint ??
        (data?.total ? s.found(data.page * data.pageSize + 1, data.page * data.pageSize + data.events.length, data.total) : s.none)}</p>
      {!loading && !!data?.events.length && (
        <>
          <table className="data-table" aria-label={title}>
            <thead><tr><th scope="col">{s.select}</th><th scope="col">{s.event}</th><th scope="col">{s.date}</th>
              <th scope="col">{s.actions}</th></tr></thead>
            <tbody>{data.events.map(row => {
              const title = row.title || s.untitled;
              const supported = row.status === "ready";
              return (
                <tr key={row.id}>
                  <td><input type="checkbox" checked={selection.has(row.id)}
                    aria-label={`${s.select} ${title}`} disabled={locked || !supported}
                    onChange={event => {
                      const checked = event.currentTarget.checked;
                      setSelection(previous => {
                        const next = new Set(previous);
                        if (checked) next.add(row.id); else next.delete(row.id);
                        return next;
                      });
                    }} /></td>
                  <td style={{ overflowWrap: "anywhere" }}>{title}
                    <p className="page-sub">{calendars.get(row.calendarId ?? "") || s.unassigned}{row.repeated && ` / ${s.repeated}`}</p>
                  </td>
                  <td>{row.start && <div>{row.start} {row.startZone ?? (row.allDay ? s.allDay : "")}</div>}
                    {row.end && <div>{row.end} {row.endZone}</div>}</td>
                  <td>{row.status === "ready" ? <Button size="sm" variant="quiet" disabled={locked}
                    aria-label={`${s.one} ${title}`} onClick={() => void save([row.id])}>{s.one}</Button>
                    : s.reasons[row.status]}</td>
                </tr>
              );
            })}</tbody>
          </table>
          <div className="filter-row">
            <Button size="sm" variant="quiet" disabled={locked || !data.page} onClick={() => navigate(data.page - 1)}>{s.prev}</Button>
            <Button size="sm" variant="quiet" disabled={locked || (data.page + 1) * data.pageSize >= data.total}
              onClick={() => navigate(data.page + 1)}>{s.next}</Button>
            <span className="page-sub">{s.selected(selection.size)}</span>
            <Button size="sm" disabled={locked || !selection.size || selection.size > 500}
              onClick={() => void save([...selection])}>{s.selectedExport}</Button>
          </div>
        </>
      )}
      {feedback && <p className="page-sub" role="status">{feedback}</p>}
    </section>
  );
}
