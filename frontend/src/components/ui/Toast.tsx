// SPDX-License-Identifier: GPL-3.0-or-later

import { useI18n } from "../../i18n/context.tsx";
import { AlertIcon, CheckIcon, CloseIcon } from "../Icons.tsx";
import { Button } from "./Button.tsx";

export interface ToastMessage {
  readonly id: number;
  readonly text: string;
  readonly tone?: "info" | "danger";
}

export function ToastRegion({
  toasts,
  onDismiss,
}: {
  readonly toasts: readonly ToastMessage[];
  readonly onDismiss: (id: number) => void;
}) {
  const { t } = useI18n();

  return (
    <div className="toast-region" aria-live="polite" aria-atomic="true">
      {toasts.map((toast) => {
        const isDanger = toast.tone === "danger";
        return (
          <div
            key={toast.id}
            className={["toast-item", isDanger ? "is-danger" : ""].filter(Boolean).join(" ")}
          >
            <span
              style={{
                display: "inline-flex",
                color: isDanger ? "var(--status-danger)" : "var(--status-ok)",
                flexShrink: 0,
              }}
            >
              {isDanger ? <AlertIcon size={16} /> : <CheckIcon size={16} />}
            </span>
            <span style={{ flex: 1 }}>{toast.text}</span>
            <Button
              variant="subtle"
              size="sm"
              aria-label={t.common.dismiss}
              onClick={() => onDismiss(toast.id)}
            >
              <CloseIcon size={14} />
            </Button>
          </div>
        );
      })}
    </div>
  );
}
