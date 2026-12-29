import { useSyncExternalStore } from "react";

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
  publish([...toasts.filter((t) => t.text !== item.text || t.action || item.action), item].slice(-3));
  return id;
}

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
