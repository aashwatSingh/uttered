import { useCallback, useSyncExternalStore } from "react";
import { closeToast, toast } from "./toast";
import { errorMessage } from "./api";

// Nothing in the backend can bring a deleted thing back, so a delete waits a few seconds
// before it is sent. The item is hidden at once. Undo simply drops the waiting delete.
// If the person leaves the window first (another app, hidden, closed), the delete is sent
// straight away: gone must mean gone, even if Uttered is then quit from the tray.

const WAIT = 6000;
let hidden: ReadonlySet<string> = new Set();
const watchers = new Set<() => void>();
const sending = new Set<Promise<void>>();
const waiting = new Map<number, { keys: string[]; send: () => Promise<unknown>; failed: string; timer: ReturnType<typeof setTimeout>; toastId: number }>();
let next = 1;

function setHidden(change: (set: Set<string>) => void) {
  const copy = new Set(hidden);
  change(copy);
  hidden = copy;
  watchers.forEach((fn) => fn());
}

function commit(id: number): Promise<void> {
  const job = waiting.get(id);
  if (!job) return Promise.resolve();
  waiting.delete(id);
  clearTimeout(job.timer);
  closeToast(job.toastId);
  const sent = send(job).finally(() => void sending.delete(sent));
  sending.add(sent);
  return sent;
}

async function send(job: { keys: string[]; send: () => Promise<unknown>; failed: string }) {
  try {
    await job.send();
    // Leave it hidden: ids are never used twice, and the list may not have reloaded yet.
  } catch (error) {
    setHidden((set) => job.keys.forEach((k) => set.delete(k)));
    toast({ text: `${errorMessage(error)}${job.failed}`, tone: "problem" });
  }
}

/** `failed` follows the reason if it cannot be deleted after all. */
export function deleteWithUndo(kind: string, ids: string[], text: string, send: () => Promise<unknown>, failed = " Nothing was deleted."): void {
  const keys = ids.map((id) => `${kind}:${id}`);
  const id = next++;
  setHidden((set) => keys.forEach((k) => set.add(k)));
  const toastId = toast({
    text,
    ms: WAIT,
    action: {
      label: "Undo",
      run: () => {
        const job = waiting.get(id);
        if (!job) return;
        clearTimeout(job.timer);
        waiting.delete(id);
        setHidden((set) => keys.forEach((k) => set.delete(k)));
      },
    },
  });
  waiting.set(id, { keys, send, failed, toastId, timer: setTimeout(() => void commit(id), WAIT) });
}

/** Resolves when everything that was deleted is gone, also what is on its way already. */
export async function flushDeletes(): Promise<void> {
  [...waiting.keys()].forEach((id) => void commit(id));
  await Promise.all([...sending]);
}

export function useHidden(kind: string): (id: string) => boolean {
  const set = useSyncExternalStore(
    (fn) => {
      watchers.add(fn);
      return () => void watchers.delete(fn);
    },
    () => hidden,
  );
  return useCallback((id: string) => set.has(`${kind}:${id}`), [set, kind]);
}

if (typeof window !== "undefined") {
  // A job leaves the list before it is sent, so two of these in a row send it once.
  for (const leaving of ["blur", "pagehide", "beforeunload"]) window.addEventListener(leaving, () => void flushDeletes());
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) void flushDeletes();
  });
}
