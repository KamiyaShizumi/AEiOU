// SPDX-License-Identifier: GPL-3.0-or-later

interface IconProps {
  readonly size?: number;
}

const svgBase = {
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.5,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
  "aria-hidden": true as const,
};

export function DeviceIcon({ size = 16 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" {...svgBase}>
      <rect x="5.5" y="2" width="9" height="16" rx="2" />
      <line x1="8.5" y1="15.5" x2="11.5" y2="15.5" />
    </svg>
  );
}

export function TabletIcon({ size = 16 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" {...svgBase}>
      <rect x="3.5" y="2" width="13" height="16" rx="2" />
      <line x1="8.5" y1="15.5" x2="11.5" y2="15.5" />
    </svg>
  );
}

export function PowerIcon({ size = 16 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" {...svgBase}>
      <path d="M11.2 2.5L5.5 10.5h4.5l-1.2 7 5.7-8h-4.5l1.2-7z" />
    </svg>
  );
}

export function BackupIcon({ size = 16 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" {...svgBase}>
      <rect x="3" y="4" width="14" height="4.5" rx="1.2" />
      <rect x="3" y="11.5" width="14" height="4.5" rx="1.2" />
      <circle cx="6.2" cy="6.25" r="0.6" fill="currentColor" stroke="none" />
      <circle cx="6.2" cy="13.75" r="0.6" fill="currentColor" stroke="none" />
    </svg>
  );
}

export function SettingsIcon({ size = 16 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" {...svgBase}>
      <line x1="3" y1="6" x2="17" y2="6" />
      <circle cx="7.5" cy="6" r="2" fill="var(--paper-rail)" />
      <line x1="3" y1="14" x2="17" y2="14" />
      <circle cx="12.5" cy="14" r="2" fill="var(--paper-rail)" />
    </svg>
  );
}

export function InfoIcon({ size = 16 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" {...svgBase}>
      <circle cx="10" cy="10" r="7.5" />
      <line x1="10" y1="9" x2="10" y2="14" />
      <circle cx="10" cy="6.2" r="0.7" fill="currentColor" stroke="none" />
    </svg>
  );
}

export function RefreshIcon({ size = 15 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" {...svgBase}>
      <path d="M16.5 10a6.5 6.5 0 1 1-1.9-4.6" />
      <polyline points="16.5 3.5 16.5 6.8 13.2 6.8" />
    </svg>
  );
}

export function CopyIcon({ size = 15 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" {...svgBase}>
      <rect x="7" y="7" width="9.5" height="9.5" rx="1.5" />
      <path d="M13 7V4.8A1.3 1.3 0 0 0 11.7 3.5H4.8A1.3 1.3 0 0 0 3.5 4.8v6.9A1.3 1.3 0 0 0 4.8 13H7" />
    </svg>
  );
}

export function LockIcon({ size = 22 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" {...svgBase}>
      <rect x="4.5" y="9" width="11" height="8" rx="1.8" />
      <path d="M7 9V6.5a3 3 0 0 1 6 0V9" />
    </svg>
  );
}

export function CheckIcon({ size = 14 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" {...svgBase}>
      <polyline points="4.5 10.5 8.2 14.2 15.8 6.2" />
    </svg>
  );
}

export function AlertIcon({ size = 15 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" {...svgBase}>
      <path d="M10 3.2L17.4 16H2.6L10 3.2z" />
      <line x1="10" y1="8" x2="10" y2="11.8" />
      <circle cx="10" cy="14" r="0.6" fill="currentColor" stroke="none" />
    </svg>
  );
}

export function LinkIcon({ size = 14 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" {...svgBase}>
      <path d="M11 4.5h4.5V9" />
      <line x1="15.5" y1="4.5" x2="9" y2="11" />
      <path d="M14.5 11.5v3a1.5 1.5 0 0 1-1.5 1.5h-8a1.5 1.5 0 0 1-1.5-1.5v-8A1.5 1.5 0 0 1 5 5h3" />
    </svg>
  );
}

export function ChevronDownIcon({ size = 14 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" {...svgBase}>
      <polyline points="5.5 7.8 10 12.2 14.5 7.8" />
    </svg>
  );
}
