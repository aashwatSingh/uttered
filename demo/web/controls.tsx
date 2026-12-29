// The app's own controls (src/ui/controls.tsx and ThemeSwitch.tsx), without the parts that need its store.

import { useEffect, useId, useState, type ButtonHTMLAttributes, type ReactNode } from "react";
import { Glide } from "../../src/ui/Glide";
import { MoonIcon, SunIcon } from "../../src/ui/Icons";

export function Button({ look = "plain", small, className = "", ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { look?: "plain" | "primary" | "quiet"; small?: boolean }) {
  return <button type="button" className={`btn ${look === "plain" ? "" : `btn-${look}`} ${small ? "btn-small" : ""} ${className}`} {...rest} />;
}

export function Toggle({ title, about, on, onChange }: { title: string; about: ReactNode; on: boolean; onChange: (on: boolean) => void }) {
  const id = useId();
  return (
    <div className="setting setting-toggle">
      <div className="setting-say">
        <h3>{title}</h3>
        <p className="hint" id={id}>
          {about}
        </p>
      </div>
      <div className="setting-do">
        <button type="button" role="switch" className="switch" aria-checked={on} aria-label={title} aria-describedby={id} onClick={() => onChange(!on)} />
      </div>
    </div>
  );
}

export function Pick<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: readonly { value: T; label: string }[]; onChange: (value: T) => void }) {
  const name = useId();
  return (
    <div className="pick" role="radiogroup" aria-label={label}>
      <Glide to="label:has(:checked)" on={value} />
      {options.map((o) => (
        <label key={o.value}>
          <input type="radio" name={name} value={o.value} checked={o.value === value} onChange={() => onChange(o.value)} />
          <span>{o.label}</span>
        </label>
      ))}
    </div>
  );
}

const isDark = () => document.documentElement.dataset.theme === "dark";

export function ThemeSwitch() {
  const [dark, setDark] = useState(isDark);
  useEffect(() => {
    const read = () => setDark(isDark());
    read();
    window.addEventListener("uttered:shade", read);
    return () => window.removeEventListener("uttered:shade", read);
  }, []);
  const change = () => {
    const theme = dark ? "light" : "dark";
    try {
      localStorage.setItem("uttered.theme", theme);
      window.dispatchEvent(new Event("uttered:theme"));
    } catch {
      // Storage is blocked. The choice then lasts as long as the page.
      document.documentElement.dataset.theme = theme;
      window.dispatchEvent(new Event("uttered:shade"));
    }
  };
  return (
    <button type="button" role="switch" className="theme-switch" aria-checked={dark} aria-label="Dark mode" title={dark ? "Switch to light" : "Switch to dark"} onClick={change}>
      <span className="theme-knob">
        <SunIcon />
        <MoonIcon />
      </span>
    </button>
  );
}
