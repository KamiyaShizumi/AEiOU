// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useI18n } from "../i18n/context.tsx";
import { workflowCopy } from "../i18n/workflows.ts";
import { Button } from "../ui/Button.tsx";

interface Page<T> { entries: T[]; total: number; page: number; page_size: number }
interface Album { id: number; name: string }
interface Member { id: number; name: string; folder: string | null; video: boolean; preview: boolean }

type OutcomeStatus = "saved" | "exists" | "missing" | "corrupt" | "unsupported" | "cancelled" | "failed";
interface ExportRow { name: string; output: string | null; status: OutcomeStatus }
interface ExportResult { cancelled: boolean; items: ExportRow[] }

export function BackupAlbumBrowser({
  token,
  encrypted,
  disabled,
  onBusyChange,
}: {
  token: string;
  encrypted: boolean;
  disabled: boolean;
  onBusyChange: (busy: boolean) => void;
}) {
  const { locale } = useI18n();
  const words = workflowCopy(locale);
  const labels = words.encryptedAlbums;
  const title = encrypted ? labels.title : words.backupAlbums.title;
  const albumName = (album: Album) => album.id === 0 ? labels.allPhotos : album.name;
  const [albums, setAlbums] = useState<Page<Album>>();
  const [catalogPage, setCatalogPage] = useState(0);
  const [selected, setSelected] = useState<Album>();
  const [page, setPage] = useState<Page<Member>>();
  const [picks, setPicks] = useState<ReadonlySet<number>>(new Set());
  const [image, setImage] = useState<{ url: string; name: string }>();
  const [exported, setExported] = useState<ExportResult>();
  const [working, setWorking] = useState<"albums" | "members" | "preview" | "export">();
  const [stopping, setStopping] = useState(false);
  const [feedback, setFeedback] = useState<string>();

  const mounted = useRef(true);
  const activeOp = useRef<string | undefined>(undefined);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      if (activeOp.current) {
        void invoke("cancel_backup_batch", { operation: activeOp.current }).catch(() => {});
      }
    };
  }, []);

  useEffect(() => () => { if (image) URL.revokeObjectURL(image.url); }, [image]);

  useEffect(() => {
    let stale = false;
    let pending: ReturnType<typeof setTimeout> | undefined;
    setWorking("albums");
    setFeedback(undefined);
    function fetchAlbums() {
      invoke<Page<Album>>("backup_albums_page", { token, encrypted, page: catalogPage })
        .then((res) => {
          if (!stale) {
            setAlbums(res);
            setWorking(undefined);
          }
        })
        .catch((reason) => {
          if (stale) return;
          if (reason === "busy") {
            pending = setTimeout(fetchAlbums, 160);
            return;
          }
          setWorking(undefined);
          setFeedback(
            reason === "missing" ? labels.noDatabase
              : reason === "unsupported" ? labels.unsupported
              : reason === "too_large" ? labels.tooLarge
              : labels.failed,
          );
        });
    }
    fetchAlbums();
    return () => {
      stale = true;
      if (pending) clearTimeout(pending);
    };
  }, [token, encrypted, catalogPage, labels.noDatabase, labels.unsupported, labels.tooLarge, labels.failed]);

  async function loadPage(album: Album, nextPage: number) {
    setWorking("members");
    setImage(undefined);
    setFeedback(undefined);
    try {
      const res = await invoke<Page<Member>>("backup_album_members_page", {
        token, encrypted, album: album.id, page: nextPage,
      });
      if (!mounted.current) return;
      setPage(res);
    } catch {
      if (mounted.current) setFeedback(labels.failed);
    } finally {
      if (mounted.current) setWorking(undefined);
    }
  }

  function selectAlbum(album: Album) {
    if (disabled || working) return;
    setSelected(album);
    setPicks(new Set());
    setExported(undefined);
    setImage(undefined);
    setPage(undefined);
    void loadPage(album, 0);
  }

  async function previewMember(member: Member) {
    if (!selected || disabled || working) return;
    setWorking("preview");
    setImage(undefined);
    setFeedback(undefined);
    try {
      const bytes = await invoke<ArrayBuffer>("preview_backup_album_member", {
        token, encrypted, album: selected.id, member: member.id,
      });
      if (!mounted.current) return;
      setImage({ url: URL.createObjectURL(new Blob([bytes], { type: "image/png" })), name: member.name });
    } catch (reason) {
      if (mounted.current) {
        setFeedback(reason === "missing" ? labels.missingPreview
          : reason === "decoder_unavailable" ? labels.decoderUnavailable
          : reason === "too_large" ? labels.previewTooLarge
          : reason === "unsupported" || reason === "invalid_image" ? labels.unsupportedPreviewFormat
          : labels.previewFailed);
      }
    } finally {
      if (mounted.current) setWorking(undefined);
    }
  }

  function toggle(id: number, checked: boolean) {
    setPicks((prev) => {
      const next = new Set(prev);
      if (checked) next.add(id);
      else next.delete(id);
      return next;
    });
  }

  async function exportSelected() {
    if (!selected || disabled || working || picks.size === 0 || activeOp.current) return;
    const operation = crypto.randomUUID();
    activeOp.current = operation;
    setWorking("export");
    setStopping(false);
    onBusyChange(true);
    setFeedback(undefined);
    setExported(undefined);
    try {
      const res = await invoke<ExportResult | null>("export_backup_album", {
        token, encrypted, album: selected.id, members: [...picks], operation, simplifiedChinese: locale === "zh-CN",
      });
      if (!mounted.current || activeOp.current !== operation) return;
      if (res) {
        setExported(res);
        const saved = res.items.filter((i) => i.status === "saved").length;
        setFeedback(res.cancelled
          ? labels.exportCancelledSummary(saved, res.items.length)
          : labels.exportSummary(saved, res.items.length));
      } else {
        setFeedback(labels.exportCancelled);
      }
    } catch (reason) {
      if (mounted.current && activeOp.current === operation) {
        setFeedback(reason === "invalid_destination" ? labels.destinationRejected : labels.exportFailed);
      }
    } finally {
      if (activeOp.current === operation) {
        activeOp.current = undefined;
        setWorking(undefined);
        setStopping(false);
        onBusyChange(false);
      }
    }
  }

  const locked = disabled || working !== undefined;

  return (
    <div aria-label={title} data-backup-album-mode={encrypted ? "encrypted" : "plain"} aria-busy={Boolean(working)}>
      <p className="page-sub" role="status">
        {working === "albums" || working === "members" ? labels.loading
          : working === "export" ? (stopping ? labels.stopping : labels.exporting)
          : feedback ?? (page?.total === 0 ? labels.emptyAlbum : albums?.entries.length === 0 ? labels.emptyLibrary : undefined)}
      </p>

      {albums && albums.entries.length > 0 && (
        <>
          <div className="filter-row">
            <span className="page-sub">{labels.albumRange(albums.page * albums.page_size + 1,
              albums.page * albums.page_size + albums.entries.length, albums.total)}</span>
            <Button size="sm" variant="quiet" disabled={locked || albums.page === 0}
              onClick={() => { setWorking("albums"); setCatalogPage(albums.page - 1); }}>{labels.prevAlbums}</Button>
            <Button size="sm" variant="quiet" disabled={locked || (albums.page + 1) * albums.page_size >= albums.total}
              onClick={() => { setWorking("albums"); setCatalogPage(albums.page + 1); }}>{labels.nextAlbums}</Button>
          </div>
          <div className="filter-row" aria-label={title} style={{ maxHeight: "12rem", overflow: "auto" }}>
            {albums.entries.map(album => (
              <Button key={album.id} variant={selected?.id === album.id ? "primary" : "quiet"}
                aria-pressed={selected?.id === album.id} disabled={locked}
                onClick={() => selectAlbum(album)}>{albumName(album)}</Button>
            ))}
          </div>
        </>
      )}

      {selected && <h3 className="section-heading">{albumName(selected)}</h3>}

      {page && page.total > 0 && (
        <>
          <p className="page-sub">
            {labels.locate(
              page.page * page.page_size + 1,
              page.page * page.page_size + page.entries.length,
              page.total,
            )}
          </p>
          <div className="filter-row">
            <Button
              size="sm"
              variant="quiet"
              disabled={locked || page.page === 0}
              onClick={() => selected && void loadPage(selected, page.page - 1)}
            >
              {labels.prevPage}
            </Button>
            <Button
              size="sm"
              variant="quiet"
              disabled={locked || (page.page + 1) * page.page_size >= page.total}
              onClick={() => selected && void loadPage(selected, page.page + 1)}
            >
              {labels.nextPage}
            </Button>
            <span className="page-sub">{labels.selectedCount(picks.size)}</span>
            <Button size="sm" variant="quiet" disabled={locked || page.entries.every(row => picks.has(row.id))}
              onClick={() => setPicks(previous => new Set([...previous, ...page.entries.map(row => row.id)]))}>
              {labels.selectPage}
            </Button>
            <Button
              size="sm"
              variant="quiet"
              disabled={locked || picks.size === 0}
              onClick={() => setPicks(new Set())}
            >
              {labels.clearSelection}
            </Button>
            <Button size="sm" disabled={locked || picks.size === 0} onClick={() => void exportSelected()}>
              {labels.exportOriginals}
            </Button>
            {working === "export" && (
              <Button
                size="sm"
                variant="quiet"
                disabled={stopping}
                onClick={() => {
                  if (activeOp.current) {
                    setStopping(true);
                    void invoke("cancel_backup_batch", { operation: activeOp.current }).catch(() => {});
                  }
                }}
              >
                {labels.cancelExport}
              </Button>
            )}
          </div>

          {image && (
            <figure style={{ margin: "12px 0" }}>
              <img src={image.url} alt={image.name} style={{ maxWidth: "100%", maxHeight: "24rem", objectFit: "contain" }} />
              <figcaption className="page-sub">{image.name}</figcaption>
              <Button size="sm" variant="quiet" onClick={() => setImage(undefined)}>{labels.closePreview}</Button>
            </figure>
          )}
          <div style={{ maxHeight: "24rem", overflow: "auto" }}>
          <table className="data-table" aria-label={labels.members}>
            <thead>
              <tr>
                <th scope="col">{labels.select}</th>
                <th scope="col">{labels.name}</th>
                <th scope="col">{labels.kind}</th>
                <th scope="col">{labels.preview}</th>
              </tr>
            </thead>
            <tbody>
              {page.entries.map((member) => (
                <tr key={member.id}>
                  <td>
                    <input
                      type="checkbox"
                      aria-label={labels.selectNamed(member.name)}
                      checked={picks.has(member.id)}
                      disabled={locked}
                      onChange={(e) => toggle(member.id, e.currentTarget.checked)}
                    />
                  </td>
                  <td style={{ overflowWrap: "anywhere" }}>{member.name}
                    {member.folder && <div className="page-sub">{member.folder}</div>}
                  </td>
                  <td>{member.video ? labels.video : labels.photo}</td>
                  <td>
                    {member.preview ? (
                      <Button
                        size="sm"
                        disabled={locked}
                        aria-label={labels.previewNamed(member.name)}
                        onClick={() => void previewMember(member)}
                      >
                        {labels.preview}
                      </Button>
                    ) : (
                      labels.unavailablePreview
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          </div>
        </>
      )}

      {exported && (
        <table className="data-table" aria-label={labels.exportResult}>
          <thead>
            <tr>
              <th scope="col">{labels.name}</th>
              <th scope="col">{labels.exportResult}</th>
            </tr>
          </thead>
          <tbody>
            {exported.items.map((item, idx) => (
              <tr key={idx}>
                <td style={{ overflowWrap: "anywhere" }}>{item.output && item.output !== item.name ? item.name + " → " + item.output : item.name}</td>
                <td>{labels.outcomes[item.status]}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

    </div>
  );
}
