// SPDX-License-Identifier: GPL-3.0-or-later

import type { KeyboardEvent } from "react";

export interface SegmentedOption<T extends string> {
  readonly value: T;
  readonly label: string;
}

export function SegmentedControl<T extends string>({
  value,
  options,
  onChange,
  ariaLabel,
}: {
  readonly value: T;
  readonly options: readonly SegmentedOption<T>[];
  readonly onChange: (value: T) => void;
  readonly ariaLabel: string;
}) {
  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const currentIndex = options.findIndex((item) => item.value === value);
    if (currentIndex === -1) return;
    if (event.key === "ArrowRight") {
      event.preventDefault();
      onChange(options[(currentIndex + 1) % options.length].value);
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      onChange(options[(currentIndex - 1 + options.length) % options.length].value);
    }
  };

  return (
    <div role="radiogroup" aria-label={ariaLabel} className="segmented" onKeyDown={handleKeyDown}>
      {options.map((option) => {
        const selected = option.value === value;
        return (
          <button
            key={option.value}
            type="button"
            role="radio"
            aria-checked={selected}
            tabIndex={selected ? 0 : -1}
            className={["segmented-item", selected ? "is-selected" : ""].filter(Boolean).join(" ")}
            onClick={() => onChange(option.value)}
          >
            {option.label}
          </button>
        );
      })}
    </div>
  );
}
