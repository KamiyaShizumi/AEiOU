// SPDX-License-Identifier: GPL-3.0-or-later

import type { ButtonHTMLAttributes } from "react";

export type ButtonVariant = "primary" | "secondary" | "subtle" | "danger";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  readonly variant?: ButtonVariant;
  readonly size?: "md" | "sm";
}

export function Button({
  variant = "secondary",
  size = "md",
  className = "",
  type = "button",
  children,
  ...rest
}: ButtonProps) {
  const variantClass = variant === "secondary" ? "" : `btn-${variant}`;
  const sizeClass = size === "sm" ? "btn-sm" : "";
  return (
    <button
      type={type}
      className={["btn", variantClass, sizeClass, className].filter(Boolean).join(" ")}
      {...rest}
    >
      {children}
    </button>
  );
}
