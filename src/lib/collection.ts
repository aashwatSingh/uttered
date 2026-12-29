import { useCallback, useRef } from "react";
import { errorMessage } from "./api";
import { useResource, type Resource } from "./store";
import { toast } from "./toast";
import { deleteWithUndo, useHidden } from "./undo";
import type { EventName } from "./types";

interface Options<T> {
  kind: string;
  event: EventName;
  load: () => Promise<T[]>;
  save: (item: T) => Promise<T[]>;
  remove: (id: string) => Promise<T[]>;
}

export interface Collection<T> extends Resource<T[]> {
  items: T[];
  /** Shows the change at once and takes it back if it cannot be kept. Resolves to an error, or null. */
  save(item: T): Promise<string | null>;
  /** The same, saying so in a message instead. */
  saveQuietly(item: T): void;
  remove(item: T, text: string): void;
}

/** A small list the person edits: words, snippets. */
export function useCollection<T extends { id: string }>(options: Options<T>): Collection<T> {
  const resource = useResource<T[]>(options.kind, options.load, options.event);
  const isHidden = useHidden(options.kind);
  const latest = useRef(options);
  latest.current = options;
  const data = useRef(resource.data);
  data.current = resource.data;
  const { set } = resource;

  const save = useCallback(
    async (item: T) => {
      const before = data.current ?? [];
      if (item.id) set(before.map((x) => (x.id === item.id ? item : x)));
      try {
        set(await latest.current.save(item));
        return null;
      } catch (error) {
        if (item.id) set((data.current ?? []).map((x) => (x.id === item.id ? (before.find((b) => b.id === x.id) ?? x) : x)));
        return errorMessage(error);
      }
    },
    [set],
  );
  const saveQuietly = useCallback((item: T) => void save(item).then((error) => error && toast({ text: error, tone: "problem" })), [save]);
  const remove = useCallback((item: T, text: string) => {
    deleteWithUndo(latest.current.kind, [item.id], text, () => latest.current.remove(item.id));
  }, []);

  return { ...resource, items: (resource.data ?? []).filter((x) => !isHidden(x.id)), save, saveQuietly, remove };
}
