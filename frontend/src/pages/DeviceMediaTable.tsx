// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useMemo, useRef, useState } from "react";
import { formatBytes } from "../backend/format.ts";
import { cancelPhotoThumbnail, readPhotoThumbnail, type DeviceMediaIndex } from "../backend/photoPreview.ts";
import { useI18n } from "../i18n/context.tsx";
import { Button } from "../ui/Button.tsx";
import { Listbox } from "../ui/Listbox.tsx";

const MAX_THUMBNAILS = 12;
const MAX_THUMBNAIL_BYTES = 160 * 1024;

type Failure = "busy" | "too_large" | "unsupported" | "invalid_image" | "decoder_unavailable" | "unavailable";
type Preview = { url: string } | { error: Failure };
type MediaKind = "all" | "photos" | "videos";
type MediaOrder = "original" | "name" | "size";

function failureOf(error: unknown): Failure {
  switch (error) {
    case "busy": case "too_large": case "unsupported": case "invalid_image": case "decoder_unavailable": return error;
    default: return "unavailable";
  }
}

export function DeviceMediaTable({ deviceId, index, selected, onSelect, disabled }: {
  readonly deviceId: string;
  readonly index: DeviceMediaIndex;
  readonly selected: readonly number[];
  readonly onSelect: (id: number, checked: boolean) => void;
  readonly disabled: boolean;
}) {
  const { t, locale } = useI18n();
  const labels = t.photos;
  const thumb = labels.thumbnails;
  const [pending, setPending] = useState<number>();
  const [previews, setPreviews] = useState<ReadonlyMap<number, Preview>>(new Map());
  const cached = useRef(new Map<number, Preview>());
  const request = useRef<string | undefined>(undefined);
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState<MediaKind>("all");
  const [order, setOrder] = useState<MediaOrder>("original");
  const collator = useMemo(() => new Intl.Collator(locale, { numeric: true, sensitivity: "base" }), [locale]);
  const rows = useMemo(() => {
    const search = query.trim().toLocaleLowerCase(locale);
    const filtered = index.entries.map((entry, id) => ({ ...entry, id })).filter(({ name, folder }) => {
      const video = /\.(mov|mp4)$/i.test(name);
      return (kind === "all" || video === (kind === "videos"))
        && (!search || name.toLocaleLowerCase(locale).includes(search) || folder.toLocaleLowerCase(locale).includes(search));
    });
    if (order !== "original") {
      filtered.sort((a, b) => (order === "size" ? b.bytes - a.bytes : collator.compare(a.name, b.name)) || a.id - b.id);
    }
    return filtered;
  }, [index.entries, query, kind, order, locale, collator]);
  const visible = new Set(rows.map(row => row.id));
  const hiddenSelected = selected.filter(id => !visible.has(id)).length;

  useEffect(() => () => {
    const active = request.current;
    request.current = undefined;
    if (active) void cancelPhotoThumbnail(active).catch(() => {});
    for (const preview of cached.current.values()) {
      if ("url" in preview) URL.revokeObjectURL(preview.url);
    }
    cached.current.clear();
  }, []);

  async function load(id: number) {
    if (request.current || disabled) return;
    const token = crypto.randomUUID();
    request.current = token;
    setPending(id);
    let next: Preview;
    try {
      const bytes = await readPhotoThumbnail(deviceId, index.scanId, id, token);
      if (request.current !== token) return;
      if (!(bytes instanceof ArrayBuffer) || bytes.byteLength === 0 || bytes.byteLength > MAX_THUMBNAIL_BYTES) {
        throw "invalid_image";
      }
      next = { url: URL.createObjectURL(new Blob([bytes], { type: "image/png" })) };
    } catch (error) {
      if (request.current !== token) return;
      next = { error: failureOf(error) };
    }
    const views = cached.current;
    views.delete(id);
    views.set(id, next);
    if (views.size > MAX_THUMBNAILS) {
      const oldest = views.keys().next().value;
      if (oldest !== undefined) {
        const removed = views.get(oldest);
        if (removed && "url" in removed) URL.revokeObjectURL(removed.url);
        views.delete(oldest);
      }
    }
    request.current = undefined;
    setPreviews(new Map(views));
    setPending(undefined);
  }

  function cancel() {
    const active = request.current;
    request.current = undefined;
    setPending(undefined);
    if (active) void cancelPhotoThumbnail(active).catch(() => {});
  }

  const failures = {
    too_large: thumb.tooLarge,
    invalid_image: thumb.invalid,
    unavailable: thumb.unavailable,
    unsupported: thumb.unsupported,
    decoder_unavailable: thumb.decoderUnavailable,
    busy: thumb.busy,
  } satisfies Record<Failure, string>;

  function cell(id: number, name: string, folder: string) {
    const label = thumb.photo(name, folder);
    if (/\.(mov|mp4)$/i.test(name)) return <span className="media-thumbnail-note">{thumb.video}</span>;
    if (!/\.(jpe?g|png|hei[cf])$/i.test(name)) return <span className="media-thumbnail-note">{thumb.unsupported}</span>;
    if (pending === id) return (
      <>
        <span role="status" className="media-thumbnail-note">{thumb.loading}</span>
        <Button variant="ghost" size="sm" onClick={cancel}>{thumb.cancel}</Button>
      </>
    );
    const preview = previews.get(id);
    if (preview && "url" in preview) return <img className="media-thumbnail" src={preview.url} alt={label} />;
    if (preview && (preview.error === "too_large" || preview.error === "unsupported" ||
      preview.error === "invalid_image" || preview.error === "decoder_unavailable")) {
      return <span role="status" className="media-thumbnail-note">{failures[preview.error]}</span>;
    }
    const action = preview ? thumb.retry : thumb.show;
    return (
      <>
        {preview && <span role="status" className="media-thumbnail-note">{failures[preview.error]}</span>}
        <Button variant="ghost" size="sm" aria-label={`${action}: ${label}`}
          disabled={disabled || pending !== undefined} onClick={() => void load(id)}>{action}</Button>
      </>
    );
  }

  return (
    <>
      <div className="filter-row">
        <input type="search" className="input" aria-label={labels.browse.search} placeholder={labels.browse.search}
          value={query} onChange={event => setQuery(event.target.value)} />
        <Listbox<MediaKind> ariaLabel={labels.browse.type} value={kind} onChange={setKind} options={[
          { value: "all", label: labels.browse.all }, { value: "photos", label: labels.browse.photos },
          { value: "videos", label: labels.browse.videos },
        ]} />
        <Listbox<MediaOrder> ariaLabel={labels.browse.order} value={order} onChange={setOrder} options={[
          { value: "original", label: labels.browse.original }, { value: "name", label: labels.browse.name },
          { value: "size", label: labels.browse.size },
        ]} />
      </div>
      <p className="page-sub" role="status">
        {rows.length ? labels.browse.count(rows.length, index.entries.length) : labels.browse.empty}
        {hiddenSelected > 0 && ` ${labels.browse.hidden(hiddenSelected)}`}
      </p>
    <table className="data-table device-media-table" aria-label={labels.deviceTitle}>
      <thead><tr><th>{labels.name}</th><th>{thumb.column}</th><th>{labels.album}</th><th>{labels.size}</th></tr></thead>
      <tbody>
        {rows.map(({ folder, name, bytes, id }) => (
          <tr key={`${folder}/${name}`}>
            <td>
              <label>
                <input type="checkbox" aria-label={labels.select(name, folder)} disabled={disabled}
                  checked={selected.includes(id)} onChange={event => onSelect(id, event.target.checked)} />
                {" "}{name}
              </label>
            </td>
            <td className="media-thumbnail-cell">{cell(id, name, folder)}</td>
            <td>{folder}</td>
            <td className="tabular">{formatBytes(bytes)}</td>
          </tr>
        ))}
      </tbody>
    </table>
    </>
  );
}
