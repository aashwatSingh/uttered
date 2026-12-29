// Where text goes in a window, and what becomes of that place when somebody types.

/** A space before and after, only where the words around the cursor need one. */
export function fit(before: string, text: string, after: string): string {
  const last = /.$/su.exec(before)?.[0] ?? "";
  const lead = /[\p{L}\p{N}.,;:!?)\]}"'”’%…]/u.test(last) && !/^[\s.,;:!?)\]}%…]/u.test(text);
  const trail = /^[\p{L}\p{N}]/u.test(after) && !/\s$/u.test(text);
  return `${lead ? " " : ""}${text}${trail ? " " : ""}`;
}

/** Where `size` characters at `at` are after an edit. Null when the edit touched them. */
export function follow(old: string, now: string, at: number, size: number): number | null {
  let head = 0;
  while (head < old.length && head < now.length && old[head] === now[head]) head++;
  let tail = 0;
  while (tail < old.length - head && tail < now.length - head && old[old.length - 1 - tail] === now[now.length - 1 - tail]) tail++;
  if (head >= at + size) return at;
  if (old.length - tail <= at) return at + now.length - old.length;
  return null;
}
