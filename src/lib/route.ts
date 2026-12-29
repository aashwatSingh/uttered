import { createContext, useContext, useSyncExternalStore } from "react";

export const PAGES = ["home", "insights", "dictionary", "snippets", "styles", "notes", "settings"] as const;
export type Page = (typeof PAGES)[number];

export const PAGE_NAMES: Record<Page, string> = {
  home: "Home",
  insights: "Insights",
  dictionary: "Dictionary",
  snippets: "Snippets",
  styles: "Styles",
  notes: "Notes",
  settings: "Settings",
};

export interface Route {
  page: Page;
  /** The part of Settings to show, or the id of an open note. */
  part: string | null;
}

// Names the tray, the bar and the shell may use for a place.
const ALIASES: Record<string, string> = {
  "": "home",
  history: "home",
  stats: "insights",
  style: "styles",
  models: "settings/models",
  model: "settings/models",
  polish: "settings/polish",
  permissions: "settings/microphone",
  permission: "settings/microphone",
  microphone: "settings/microphone",
  shortcuts: "settings/shortcuts",
  privacy: "settings/privacy",
  about: "settings/about",
  opensettings: "settings",
  openpolish: "settings/polish",
  openmodels: "settings/models",
  openpermissions: "settings/microphone",
};

export function parseRoute(input: string): Route {
  const clean = input.replace(/^#?\/?/, "").replace(/[/:]+/g, "/").replace(/\/$/, "");
  const full = ALIASES[clean.toLowerCase()] ?? clean;
  const [page = "", ...rest] = full.split("/");
  const known = PAGES.find((p) => p === page.toLowerCase());
  if (!known) return { page: "home", part: null };
  return { page: known, part: rest.join("/") || null };
}

export const hrefFor = (page: Page, part?: string | null) => `#/${page}${part ? `/${part}` : ""}`;

export function go(target: string): void {
  const { page, part } = parseRoute(target);
  const href = hrefFor(page, part);
  if (window.location.hash === href) window.dispatchEvent(new Event("hashchange"));
  else window.location.hash = href;
}

let current = typeof window === "undefined" ? { page: "home" as Page, part: null } : parseRoute(window.location.hash);
let visits = 0;
const subscribe = (fn: () => void) => {
  const update = () => {
    current = { ...parseRoute(window.location.hash) };
    visits++;
    fn();
  };
  window.addEventListener("hashchange", update);
  return () => window.removeEventListener("hashchange", update);
};

/** A page that is sliding out still shows what it showed. */
export const HeldRoute = createContext<Route | null>(null);
export function useRoute(): Route {
  const now = useSyncExternalStore(subscribe, () => current);
  return useContext(HeldRoute) ?? now;
}
export const visitCount = () => visits;
