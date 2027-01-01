import { useEffect, useId, useRef, type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode } from "react";
import { useDelayed } from "../lib/store";
import { keyLabels, spokenShortcut } from "../lib/keys";
import type { Platform } from "../lib/types";
import { Glide } from "./Glide";

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  look?: "plain" | "primary" | "quiet";
  small?: boolean;
  /** Work is under way: the button stays the same size, ignores presses and says so. */
  busy?: boolean;
}

export function Button({ look = "plain", small, busy, className = "", onClick, children, ...rest }: ButtonProps) {
  const shown = useDelayed(Boolean(busy));
  return (
    <button
      type="button"
      className={`btn ${look === "plain" ? "" : `btn-${look}`} ${small ? "btn-small" : ""} ${className}`}
      aria-busy={busy || undefined}
      onClick={busy ? undefined : onClick}
      {...rest}
    >
      {children}
      {shown && <span className="dots" aria-hidden="true" />}
    </button>
  );
}

interface SwitchProps {
  on: boolean;
  label: string;
  describedBy?: string;
  disabled?: boolean;
  onChange: (on: boolean) => void;
}

export function Switch({ on, label, describedBy, disabled, onChange }: SwitchProps) {
  return (
    <button type="button" role="switch" className="switch" aria-checked={on} aria-label={label} aria-describedby={describedBy} disabled={disabled} onClick={() => onChange(!on)} />
  );
}

interface PickProps<T extends string> {
  label: string;
  value: T;
  options: readonly { value: T; label: string }[];
  disabled?: boolean;
  /** A click on the choice that is made already counts too: it says that it is meant. */
  confirmable?: boolean;
  onChange: (value: T) => void;
}

/** A row of choices where all of them can be seen. */
export function Pick<T extends string>({ label, value, options, disabled, confirmable, onChange }: PickProps<T>) {
  const name = useId();
  return (
    <div className="pick" role="radiogroup" aria-label={label}>
      <Glide to="label:has(:checked)" on={value} />
      {options.map((o) => (
        <label key={o.value}>
          <input
            type="radio"
            name={name}
            value={o.value}
            checked={o.value === value}
            disabled={disabled}
            onChange={() => onChange(o.value)}
            onClick={() => confirmable && o.value === value && onChange(o.value)}
          />
          <span>{o.label}</span>
        </label>
      ))}
    </div>
  );
}

interface SelectProps<T extends string> {
  label: string;
  value: T;
  options: readonly { value: T; label: string; disabled?: boolean }[];
  disabled?: boolean;
  onChange: (value: T) => void;
}

export function Select<T extends string>({ label, value, options, disabled, onChange }: SelectProps<T>) {
  return (
    <select className="select" aria-label={label} value={value} disabled={disabled} onChange={(ev) => onChange(ev.target.value as T)}>
      {options.map((o) => (
        <option key={o.value} value={o.value} disabled={o.disabled}>
          {o.label}
        </option>
      ))}
    </select>
  );
}

interface FieldProps extends InputHTMLAttributes<HTMLInputElement> {
  label: string;
  hint?: ReactNode;
  error?: string | null;
  mono?: boolean;
}

export function Field({ label, hint, error, mono, className = "", ...rest }: FieldProps) {
  const id = useId();
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <input
        id={id}
        className={`input ${mono ? "input-mono" : ""} ${className}`}
        autoComplete="off"
        aria-invalid={error ? true : undefined}
        aria-describedby={error || hint ? `${id}-note` : undefined}
        {...rest}
      />
      {(error || hint) && (
        <p id={`${id}-note`} className={error ? "wrong" : "hint"} role={error ? "alert" : undefined}>
          {error || hint}
        </p>
      )}
    </div>
  );
}

export function Keys({ shortcut, platform }: { shortcut: string; platform: Platform }) {
  return (
    <span className="keys">
      <span className="sr">{spokenShortcut(shortcut, platform)}</span>
      {keyLabels(shortcut, platform).map((k, i) => (
        <kbd key={i} className="key" aria-hidden="true">
          {k.cap}
        </kbd>
      ))}
    </span>
  );
}

/** A row that unfolds. What is inside is only built the first time it opens. */
export function Fold({ open, onToggle, summary, label, id, children }: { open: boolean; onToggle: () => void; summary: ReactNode; label?: string; id: string; children: () => ReactNode }) {
  const built = useRef(false);
  if (open) built.current = true;
  return (
    <>
      <button type="button" className="row-head" aria-expanded={open} aria-controls={`${id}-body`} aria-label={label} onClick={onToggle}>
        {summary}
        <span className="chev" aria-hidden="true" />
      </button>
      <div className="fold" data-open={open || undefined} id={`${id}-body`} inert={!open}>
        <div className="fold-in">{built.current && children()}</div>
      </div>
    </>
  );
}

export function Progress({ label, value, busy }: { label: string; value: number; busy?: boolean }) {
  const percent = Math.round(Math.min(1, Math.max(0, value)) * 100);
  return (
    <div className="progress" role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={busy ? undefined : percent} data-busy={busy || undefined}>
      <i style={busy ? undefined : { transform: `scaleX(${percent / 100})` }} />
    </div>
  );
}

/** Says a list could not be read, with a way to try again. */
export function Problem({ title, message, onRetry }: { title: string; message: string; onRetry?: () => void }) {
  return (
    <div className="problem" role="alert">
      <h2>{title}</h2>
      <p>{message}</p>
      {onRetry && <Button onClick={onRetry}>Try again</Button>}
    </div>
  );
}

/** Holds the space of a list while it is read. Stays blank for the first moments. */
export function Ghosts({ rows = 5, what }: { rows?: number; what: string }) {
  const shown = useDelayed(true);
  return (
    <div className="ghosts" role="status">
      {shown && <span className="sr">Reading {what}</span>}
      {Array.from({ length: rows }, (_, i) => (
        <div key={i} className="ghost-row" data-shown={shown || undefined} aria-hidden="true">
          <span className="ghost" style={{ width: "3.5rem" }} />
          <span className="ghost" style={{ width: `${62 - ((i * 17) % 34)}%` }} />
        </div>
      ))}
    </div>
  );
}

export function useTitle(title: string) {
  useEffect(() => {
    document.title = title === "Home" ? "Uttered" : `${title}, Uttered`;
  }, [title]);
}
