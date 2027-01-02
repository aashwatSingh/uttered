import { useSyncExternalStore } from "react";
import { errorMessage } from "./api";

export interface Toast {
  id: number;
  text: string;
  tone: "plain" | "problem";
  action?: { label: string; run: () => void };
  ms: number;
}

let toasts: Toast[] = [];
let next = 1;
const watchers = new Set<() => void>();
const publish = (list: Toast[]) => {
  toasts = list;
  watchers.forEach((fn) => fn());
};

export function toast(options: { text: string; tone?: Toast["tone"]; action?: Toast["action"]; ms?: number }): number {
  const id = next++;
  const item: Toast = { id, tone: "plain", ms: options.action ? 6000 : options.tone === "problem" ? 8000 : 3200, ...options };
  // The same words twice say nothing new.
  const list = [...toasts.filter((t) => t.text !== item.text || t.action || item.action), item];
  // Three at a time. One with a button stays until its time is up, or its Undo would go with it.
  let over = list.length - 3;
  publish(list.filter((t) => t === item || t.action || over-- <= 0));
  return id;
}

/** Says why something did not work. */
export const tell = (error: unknown): void => void toast({ text: errorMessage(error), tone: "problem" });

export const closeToast = (id: number) => publish(toasts.filter((t) => t.id !== id));
export const clearToasts = () => publish([]);

export const useToasts = () =>
  useSyncExternalStore(
    (fn) => {
      watchers.add(fn);
      return () => void watchers.delete(fn);
    },
    () => toasts,
  );
