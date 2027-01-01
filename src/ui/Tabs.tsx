import { useRef, type KeyboardEvent } from "react";
import { Glide } from "./Glide";

interface TabsProps<T extends string> {
  /** Each panel has the id `<id>-<value>`. */
  id: string;
  label: string;
  value: T | null;
  tabs: readonly { value: T; label: string }[];
  className?: string;
  onChange: (value: T) => void;
}

/** The parts of one thing, one at a time. The mark slides, as in every row of choices. */
export function Tabs<T extends string>({ id, label, value, tabs, className = "", onChange }: TabsProps<T>) {
  const row = useRef<HTMLDivElement>(null);
  const keys = (ev: KeyboardEvent) => {
    const at = tabs.findIndex((t) => t.value === value);
    const to = { ArrowRight: at + 1, ArrowLeft: at - 1, Home: 0, End: tabs.length - 1 }[ev.key];
    const next = to === undefined ? undefined : tabs[(to + tabs.length) % tabs.length];
    if (!next) return;
    ev.preventDefault();
    onChange(next.value);
    row.current?.querySelector<HTMLElement>(`[data-tab="${next.value}"]`)?.focus();
  };
  return (
    <div className={`pick tabs ${className}`} role="tablist" aria-label={label} ref={row} onKeyDown={keys}>
      <Glide to='[aria-selected="true"]' on={value} />
      {tabs.map((t, i) => (
        <button
          key={t.value}
          type="button"
          role="tab"
          id={`${id}-tab-${t.value}`}
          data-tab={t.value}
          aria-controls={`${id}-${t.value}`}
          aria-selected={t.value === value}
          tabIndex={t.value === value || (value === null && i === 0) ? 0 : -1}
          onClick={() => onChange(t.value)}
        >
          {t.label}
        </button>
      ))}
    </div>
  );
}
