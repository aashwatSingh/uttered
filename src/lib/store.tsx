import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api, errorMessage } from "./api";
import { toast } from "./toast";
import type { AppInfo, DeepPartial, EventName, Events, ModelInfo, ModelProgress, Permissions, SessionState, Settings, UpdateInfo } from "./types";

export function useEvent<E extends EventName>(event: E, fn: (payload: Events[E]) => void): void {
  const latest = useRef(fn);
  latest.current = fn;
  useEffect(() => api.on(event, (payload) => latest.current(payload)), [event]);
}

/** Lays a partial change over a full object without touching the original. */
export function overlay<T>(base: T, patch: DeepPartial<T>): T {
  if (patch === null || typeof patch !== "object" || Array.isArray(patch) || base === null || typeof base !== "object") return patch as T;
  const out = { ...base } as Record<string, unknown>;
  for (const [key, value] of Object.entries(patch as object)) {
    if (value !== undefined) out[key] = overlay(out[key], value as never);
  }
  return out as T;
}

export type Loaded<T> = { state: "loading" } | { state: "failed"; message: string } | { state: "ready"; value: T };

export interface App {
  settings: Settings;
  permissions: Permissions;
  info: AppInfo;
  session: SessionState;
  models: ModelInfo[] | null;
  modelsError: string | null;
  progress: Record<string, DownloadProgress>;
  update: UpdateInfo | null;
  dismissUpdate(): void;
  change(patch: DeepPartial<Settings>): Promise<boolean>;
  setModels(models: ModelInfo[]): void;
  reloadModels(): void;
  refreshPermissions(): void;
}

export interface DownloadProgress extends ModelProgress {
  /** Bytes per second, smoothed. Null until there is enough to judge. */
  speed: number | null;
}

const AppContext = createContext<App | null>(null);

export function useApp(): App {
  const app = useContext(AppContext);
  if (!app) throw new Error("useApp outside AppProvider");
  return app;
}

interface Boot {
  settings: Settings;
  permissions: Permissions;
  info: AppInfo;
  session: SessionState;
}

export function AppProvider({ children, waiting }: { children: ReactNode; waiting: (boot: Loaded<Boot>, retry: () => void) => ReactNode }) {
  const [boot, setBoot] = useState<Loaded<Boot>>({ state: "loading" });
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let live = true;
    Promise.all([api.getSettings(), api.getPermissions(), api.appInfo(), api.getSession()]).then(
      ([settings, permissions, info, session]) => live && setBoot({ state: "ready", value: { settings, permissions, info, session } }),
      (error) => live && setBoot({ state: "failed", message: errorMessage(error) }),
    );
    return () => {
      live = false;
    };
  }, [attempt]);

  if (boot.state !== "ready") {
    return waiting(boot, () => {
      setBoot({ state: "loading" });
      setAttempt((n) => n + 1);
    });
  }
  return <Ready boot={boot.value}>{children}</Ready>;
}

function Ready({ boot, children }: { boot: Boot; children: ReactNode }) {
  const [saved, setSaved] = useState(boot.settings);
  const [pending, setPending] = useState<{ id: number; patch: DeepPartial<Settings> }[]>([]);
  const [permissions, setPermissions] = useState(boot.permissions);
  const [session, setSession] = useState(boot.session);
  const [models, setModels] = useState<ModelInfo[] | null>(null);
  const [modelsError, setModelsError] = useState<string | null>(null);
  const [progress, setProgress] = useState<Record<string, DownloadProgress>>({});
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const nextPatch = useRef(0);
  const speeds = useRef(new Map<string, { at: number; bytes: number; speed: number | null }>());

  // What is on screen is what was saved, with changes still on their way laid over it.
  // A change that fails is lifted off again, so the control goes back by itself.
  const settings = useMemo(() => pending.reduce((s, p) => overlay(s, p.patch), saved), [saved, pending]);

  const change = useCallback(async (patch: DeepPartial<Settings>) => {
    const id = nextPatch.current++;
    setPending((list) => [...list, { id, patch }]);
    try {
      setSaved(await api.updateSettings(patch));
      return true;
    } catch (error) {
      toast({ text: `${errorMessage(error)} Your change was not kept.`, tone: "problem" });
      return false;
    } finally {
      setPending((list) => list.filter((p) => p.id !== id));
    }
  }, []);

  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => void (here.current = false);
  }, []);
  const reloadModels = useCallback(() => {
    setModelsError(null);
    // The list can arrive after the window has gone.
    api.listModels().then(
      (list) => here.current && setModels(list),
      (error) => here.current && setModelsError(errorMessage(error)),
    );
  }, []);
  // Which model is recommended depends on the language.
  useEffect(reloadModels, [reloadModels, saved.language]);

  useEvent("settingsChanged", (next) => {
    setSaved(next);
    // Also sent when a check of a model's files changed its state.
    reloadModels();
  });
  useEvent("permissionsChanged", setPermissions);
  useEvent("session", setSession);
  useEvent("updateAvailable", (info) => {
    if (info.newer && localStorage.getItem("uttered.skippedUpdate") !== info.latest) setUpdate(info);
  });
  useEvent("modelProgress", (p) => {
    const now = performance.now();
    const last = speeds.current.get(p.id);
    let speed = last?.speed ?? null;
    if (p.phase !== "downloading") speeds.current.delete(p.id);
    else if (!last || p.receivedBytes < last.bytes) speeds.current.set(p.id, { at: now, bytes: p.receivedBytes, speed: null });
    else if (now - last.at >= 500) {
      const fresh = ((p.receivedBytes - last.bytes) / (now - last.at)) * 1000;
      speed = last.speed === null ? fresh : last.speed * 0.7 + fresh * 0.3;
      speeds.current.set(p.id, { at: now, bytes: p.receivedBytes, speed });
    }
    setProgress((all) => ({ ...all, [p.id]: { ...p, speed } }));
    if (["done", "failed", "cancelled"].includes(p.phase)) reloadModels();
  });

  // Someone may switch the microphone on in system settings and come straight back.
  const refreshPermissions = useCallback(() => {
    api.getPermissions().then(
      (fresh) => setPermissions((old) => (JSON.stringify(old) === JSON.stringify(fresh) ? old : fresh)),
      () => undefined,
    );
  }, []);
  useEffect(() => {
    window.addEventListener("focus", refreshPermissions);
    return () => window.removeEventListener("focus", refreshPermissions);
  }, [refreshPermissions]);

  useEffect(() => {
    try {
      localStorage.setItem("uttered.theme", settings.theme);
    } catch {
      // The theme still applies to this window.
    }
    window.dispatchEvent(new Event("uttered:theme"));
  }, [settings.theme]);

  const dismissUpdate = useCallback(() => {
    if (update?.latest) localStorage.setItem("uttered.skippedUpdate", update.latest);
    setUpdate(null);
  }, [update]);

  const value = useMemo<App>(
    () => ({ settings, permissions, info: boot.info, session, models, modelsError, progress, update, dismissUpdate, change, setModels, reloadModels, refreshPermissions }),
    [settings, permissions, boot.info, session, models, modelsError, progress, update, dismissUpdate, change, reloadModels, refreshPermissions],
  );
  return <AppContext.Provider value={value}>{children}</AppContext.Provider>;
}

/** While something about permissions is on screen, notice a change made in system settings. */
export function usePermissionWatch(): void {
  const { refreshPermissions } = useApp();
  useEffect(() => {
    const timer = setInterval(() => !document.hidden && refreshPermissions(), 2000);
    return () => clearInterval(timer);
  }, [refreshPermissions]);
}

// Lists that several pages read. Kept between visits, so going back never flashes empty.
const cache = new Map<string, unknown>();
export const forgetLists = () => cache.clear();

export interface Resource<T> {
  data: T | undefined;
  error: string | null;
  loading: boolean;
  reload(): void;
  set(value: T): void;
}

export function useResource<T>(key: string, load: () => Promise<T>, event?: EventName): Resource<T> {
  const [data, setData] = useState<T | undefined>(() => cache.get(key) as T | undefined);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const turn = useRef(0);
  const loader = useRef(load);
  loader.current = load;

  const set = useCallback(
    (value: T) => {
      turn.current++;
      cache.set(key, value);
      setData(value);
      setError(null);
      setLoading(false);
    },
    [key],
  );
  const reload = useCallback(() => {
    const mine = ++turn.current;
    setLoading(true);
    loader.current().then(
      (value) => {
        if (mine === turn.current) set(value);
      },
      (reason) => {
        if (mine !== turn.current) return;
        setError(errorMessage(reason));
        setLoading(false);
      },
    );
  }, [set]);

  useEffect(() => {
    reload();
    return () => {
      turn.current++;
    };
  }, [reload]);
  useEffect(() => (event ? api.on(event, reload) : undefined), [event, reload]);

  return { data, error, loading, reload, set };
}

/** True once something has been going on long enough to be worth mentioning. */
export function useDelayed(active: boolean, ms = 200): boolean {
  const [shown, setShown] = useState(false);
  useEffect(() => {
    if (!active) {
      setShown(false);
      return;
    }
    const timer = setTimeout(() => setShown(true), ms);
    return () => clearTimeout(timer);
  }, [active, ms]);
  return active && shown;
}
