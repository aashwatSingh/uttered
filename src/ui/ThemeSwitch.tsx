import { useEffect, useState } from "react";
import { useApp } from "../lib/store";
import { MoonIcon, SunIcon } from "./Icons";

const isDark = () => document.documentElement.dataset.theme === "dark";

/** Light or dark, whatever the choice in Settings. Pressing it makes the choice, instead of the system. */
export function ThemeSwitch() {
  const { change } = useApp();
  const [dark, setDark] = useState(isDark);
  useEffect(() => {
    const read = () => setDark(isDark());
    read();
    window.addEventListener("uttered:shade", read);
    return () => window.removeEventListener("uttered:shade", read);
  }, []);
  return (
    <button
      type="button"
      role="switch"
      className="theme-switch"
      aria-checked={dark}
      aria-label="Dark mode"
      title={dark ? "Switch to light" : "Switch to dark"}
      onClick={() => void change({ theme: dark ? "light" : "dark" })}
    >
      <span className="theme-knob">
        <SunIcon />
        <MoonIcon />
      </span>
    </button>
  );
}
