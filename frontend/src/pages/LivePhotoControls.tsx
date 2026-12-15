// SPDX-License-Identifier: GPL-3.0-or-later

import type { DeviceMediaIndex, LivePhotoCheck, LivePhotoPair } from "../backend/photoPreview.ts";
import { useI18n } from "../i18n/context.tsx";
import { Button } from "../ui/Button.tsx";

export function LivePhotoControls({ index, selectedCount, pending, result, error, chosen, disabled, onCheck, onChoose }: {
  readonly index: DeviceMediaIndex;
  readonly selectedCount: number;
  readonly pending: boolean;
  readonly result?: LivePhotoCheck;
  readonly error?: string;
  readonly chosen?: LivePhotoPair;
  readonly disabled: boolean;
  readonly onCheck: () => void;
  readonly onChoose: (pair: LivePhotoPair) => void;
}) {
  const { t } = useI18n();
  const labels = t.photos.live;
  const name = (id: number) => {
    const { folder, name } = index.entries[id];
    return t.photos.thumbnails.photo(name, folder);
  };
  const undecided = result?.entries.flatMap(([id, status]) =>
    status === "matched" ? [] : [<li key={id}>{name(id)} — {labels[status]}</li>]);
  return (
    <section className="media-export-controls" aria-label={labels.name}>
      <div className="filter-row">
        <Button variant="quiet" aria-describedby="live-photo-help"
          disabled={disabled || pending || selectedCount < 2 || selectedCount > 8} onClick={onCheck}>
          {labels.check}
        </Button>
      </div>
      <p id="live-photo-help" className="page-sub">{labels.help}</p>
      <p role="status" className="page-sub">
        {pending ? labels.checking : error ?? (result ? labels.result(result.pairs.length) : "")}
      </p>
      {result?.pairs.map(pair => (
        <div className="filter-row" key={pair.photo}>
          <span>{name(pair.photo)} + {name(pair.video)}</span>
          {chosen?.photo === pair.photo && chosen.video === pair.video
            ? <span role="status">{labels.chosen}</span>
            : <Button variant="quiet" disabled={disabled} onClick={() => onChoose(pair)}>{labels.choose}</Button>}
        </div>
      ))}
      {!!undecided?.length && (
        <ul className="page-sub">{undecided}</ul>
      )}
    </section>
  );
}
