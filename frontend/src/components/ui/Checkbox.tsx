// SPDX-License-Identifier: GPL-3.0-or-later

import { CheckIcon } from "../Icons.tsx";

export function Checkbox({
  checked,
  onChange,
  label,
  disabled = false,
}: {
  readonly checked: boolean;
  readonly onChange: (checked: boolean) => void;
  readonly label: string;
  readonly disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={checked}
      disabled={disabled}
      className="aeiou-checkbox"
      onClick={() => onChange(!checked)}
    >
      <span className={["aeiou-checkbox-box", checked ? "is-checked" : ""].filter(Boolean).join(" ")}>
        {checked && <CheckIcon size={13} />}
      </span>
      <span>{label}</span>
    </button>
  );
}
