// SPDX-License-Identifier: GPL-3.0-or-later

import type { ReactNode } from "react";

export interface FactRow {
  readonly key: string;
  readonly label: string;
  readonly value: ReactNode;
  readonly source?: string;
}

export function FactList({ rows }: { readonly rows: readonly FactRow[] }) {
  if (rows.length === 0) return null;

  return (
    <dl className="fact-list">
      {rows.map((row) => (
        <div key={row.key} className="fact-row">
          <dt className="fact-term">{row.label}</dt>
          <dd className="fact-value">
            <span className="tabular">{row.value}</span>
            {row.source && <span className="fact-source">{row.source}</span>}
          </dd>
        </div>
      ))}
    </dl>
  );
}
