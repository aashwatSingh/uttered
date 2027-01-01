// What the tests of the meeting pages share: the real page, the pretend backend, and time that stands still.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, vi } from "vitest";
import { api } from "../lib/api";
import type { MockApi } from "../lib/mock";
import { AppProvider, forgetLists } from "../lib/store";
import { clearToasts } from "../lib/toast";
import type { Line, Meeting, Note, Settings } from "../lib/types";
import { Notes } from "../pages/Notes";
import { Toaster } from "../ui/Toaster";

// jsdom has no modal dialogs, draws nothing and does not scroll.
HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
  this.open = true;
};
HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) {
  this.open = false;
};
Element.prototype.scrollIntoView = () => undefined;
Element.prototype.scrollTo = (() => undefined) as never;
window.scrollTo = (() => undefined) as never;
HTMLCanvasElement.prototype.getContext = (() => null) as never;

export const mock = api as MockApi;
const asItWas = structuredClone((mock.meetings as unknown as { kept: Map<string, Meeting & { lines: Line[] }> }).kept.get("m1")!);
const itsNote = { ...(mock as unknown as { notes: Note[] }).notes.find((n) => n.id === "m1")! };
/** In small steps, because React only draws between them. */
export const pass = async (ms: number) => {
  for (let gone = 0; gone < ms; gone += 50) await act(() => vi.advanceTimersByTimeAsync(Math.min(50, ms - gone)));
};
export const inside = mock as unknown as { notes: Note[]; settings: Settings; meetings: { kept: Map<string, Meeting & { lines: Line[] }> } };
export const saved = (id: string) => inside.notes.find((n) => n.id === id);
export const state = () => mock.meetings.current();
export const liveId = () => {
  const s = state();
  return s.kind === "idle" ? "" : s.noteId;
};

export async function show(hash: string) {
  render(
    <AppProvider waiting={() => null}>
      <Notes />
      <Toaster />
    </AppProvider>,
  );
  await pass(50);
  window.location.hash = hash;
  act(() => void window.dispatchEvent(new Event("hashchange")));
  await pass(200);
}
export const mine = () => screen.getByLabelText<HTMLTextAreaElement>("My notes", { selector: "textarea" });
export const write = (text: string) => fireEvent.change(mine(), { target: { value: text } });
export const press = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
export const openPart = () => screen.queryAllByRole("tab", { selected: true }).map((t) => t.textContent);
export const pane = (name: string) => document.querySelector<HTMLElement>(`.pane-${name}`)!;

/** Starts a recording from the list and waits until it runs. */
export async function recording() {
  press("Record a meeting");
  await pass(1200);
  expect(state().kind).toBe("recording");
}

/** A clean start for every test, with the recorded meeting `m1` as it was. */
export function startClean() {
  beforeEach(() => {
    vi.useFakeTimers();
    inside.settings.meetings.told = true;
    inside.meetings.kept.set("m1", structuredClone(asItWas));
    if (!saved("m1")) inside.notes.push(itsNote);
    forgetLists();
    clearToasts();
  });
  afterEach(async () => {
    cleanup();
    mock.flags.clear();
    if (state().kind === "recording") mock.meetings.stop();
    await vi.advanceTimersByTimeAsync(20_000);
    vi.useRealTimers();
  });
}
