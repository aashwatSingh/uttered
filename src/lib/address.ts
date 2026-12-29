// Where AI polish would send words. The same rules as the backend's, for the page and the mock.

export function hostOf(url: string): string | null {
  try {
    return new URL(url).host || null;
  } catch {
    return null;
  }
}

export const isLocal = (url: string) => {
  const host = hostOf(url)?.replace(/:\d+$/, "");
  return host === "localhost" || host === "127.0.0.1" || host === "[::1]" || Boolean(host?.endsWith(".localhost"));
};

/** Why words may not be sent to this address, or null when they may. */
export function addressProblem(url: string): string | null {
  if (!url) return "Type the address first.";
  if (!hostOf(url) || !/^https?:\/\//i.test(url)) return "Start with https:// or http://";
  const host = hostOf(url)!.replace(/:\d+$/, "");
  if (/^http:/i.test(url) && host !== "localhost" && host !== "127.0.0.1") return "Use an https:// address. Plain http only works for this computer.";
  return null;
}
