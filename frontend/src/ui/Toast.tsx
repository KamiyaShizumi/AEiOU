// SPDX-License-Identifier: GPL-3.0-or-later

export interface ToastItem {
  readonly id: number;
  readonly text: string;
  readonly tone: "info" | "danger";
}

export function ToastRegion({
  toasts,
  closeLabel,
  onDismiss,
}: {
  readonly toasts: readonly ToastItem[];
  readonly closeLabel: string;
  readonly onDismiss: (id: number) => void;
}) {
  if (toasts.length === 0) return null;

  return (
    <div className="toast-region" aria-live="polite">
      {toasts.map((toast) => (
        <div
          key={toast.id}
          role={toast.tone === "danger" ? "alert" : "status"}
          className={`toast${toast.tone === "danger" ? " is-danger" : ""}`}
        >
          <span>{toast.text}</span>
          <button
            type="button"
            className="toast-close"
            aria-label={closeLabel}
            onClick={() => onDismiss(toast.id)}
          >
            ×
          </button>
        </div>
      ))}
    </div>
  );
}
