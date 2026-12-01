// SPDX-License-Identifier: GPL-3.0-or-later

export function Switch({
  checked,
  onChange,
  ariaLabel,
  disabled = false,
}: {
  readonly checked: boolean;
  readonly onChange: (checked: boolean) => void;
  readonly ariaLabel: string;
  readonly disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      disabled={disabled}
      className="aeiou-switch"
      onClick={() => onChange(!checked)}
    >
      <span className="aeiou-switch-thumb" />
    </button>
  );
}
