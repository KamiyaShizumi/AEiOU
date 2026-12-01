// SPDX-License-Identifier: GPL-3.0-or-later

import {
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";
import { CheckIcon, ChevronDownIcon } from "../Icons.tsx";

export interface SelectOption<T extends string> {
  readonly value: T;
  readonly label: string;
}

export interface SelectProps<T extends string> {
  readonly value: T;
  readonly options: readonly SelectOption<T>[];
  readonly onChange: (value: T) => void;
  readonly ariaLabel: string;
  readonly size?: "md" | "sm";
  readonly disabled?: boolean;
  readonly className?: string;
}

export function Select<T extends string>({
  value,
  options,
  onChange,
  ariaLabel,
  size = "md",
  disabled = false,
  className = "",
}: SelectProps<T>) {
  const [open, setOpen] = useState(false);
  const selectedIdx = Math.max(
    0,
    options.findIndex((item) => item.value === value),
  );
  const [activeIndex, setActiveIndex] = useState(selectedIdx);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const listId = useId();

  useEffect(() => {
    setActiveIndex(selectedIdx);
  }, [selectedIdx]);

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", handlePointerDown);
    return () => document.removeEventListener("mousedown", handlePointerDown);
  }, [open]);

  const commit = (idx: number) => {
    const option = options[idx];
    if (!option) return;
    onChange(option.value);
    setOpen(false);
    triggerRef.current?.focus();
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (disabled || options.length === 0) return;
    switch (event.key) {
      case "ArrowDown": {
        event.preventDefault();
        if (!open) {
          setOpen(true);
          setActiveIndex(selectedIdx);
        } else {
          setActiveIndex((prev) => (prev + 1) % options.length);
        }
        break;
      }
      case "ArrowUp": {
        event.preventDefault();
        if (!open) {
          setOpen(true);
          setActiveIndex(selectedIdx);
        } else {
          setActiveIndex((prev) => (prev - 1 + options.length) % options.length);
        }
        break;
      }
      case "Home":
        if (open) {
          event.preventDefault();
          setActiveIndex(0);
        }
        break;
      case "End":
        if (open) {
          event.preventDefault();
          setActiveIndex(options.length - 1);
        }
        break;
      case "Enter":
      case " ":
        event.preventDefault();
        if (open) {
          commit(activeIndex);
        } else {
          setOpen(true);
        }
        break;
      case "Escape":
        if (open) {
          event.preventDefault();
          setOpen(false);
          triggerRef.current?.focus();
        }
        break;
    }
  };

  const selectedOption = options[selectedIdx];

  return (
    <div ref={rootRef} className={["aeiou-select", className].filter(Boolean).join(" ")}>
      <button
        ref={triggerRef}
        type="button"
        role="combobox"
        aria-label={ariaLabel}
        aria-expanded={open}
        aria-controls={listId}
        aria-haspopup="listbox"
        aria-activedescendant={open ? `${listId}-opt-${activeIndex}` : undefined}
        disabled={disabled}
        className={[
          "aeiou-select-trigger",
          size === "sm" ? "aeiou-select-trigger-sm" : "",
        ]
          .filter(Boolean)
          .join(" ")}
        onClick={() => !disabled && setOpen((prev) => !prev)}
        onKeyDown={handleKeyDown}
      >
        <span>{selectedOption?.label ?? ""}</span>
        <ChevronDownIcon size={14} />
      </button>

      {open && (
        <ul id={listId} role="listbox" aria-label={ariaLabel} className="aeiou-select-list">
          {options.map((option, idx) => {
            const isSelected = option.value === value;
            const isActive = idx === activeIndex;
            return (
              <li
                key={option.value}
                id={`${listId}-opt-${idx}`}
                role="option"
                aria-selected={isSelected}
                className={[
                  "aeiou-select-option",
                  isSelected ? "is-selected" : "",
                  isActive ? "is-active" : "",
                ]
                  .filter(Boolean)
                  .join(" ")}
                onMouseEnter={() => setActiveIndex(idx)}
                onMouseDown={(e) => {
                  e.preventDefault();
                  commit(idx);
                }}
              >
                <span>{option.label}</span>
                {isSelected && <CheckIcon size={14} />}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
