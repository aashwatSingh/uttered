import { api } from "../lib/api";
import { tell } from "../lib/toast";
import { flushDeletes } from "../lib/undo";
import type { MeetingPart } from "../lib/types";

// A deleted line waits a few seconds for its Undo. What leaves the note, or is written from it,
// must not have it any more: what is gone on the screen is gone.

export async function copyMeeting(noteId: string, what: MeetingPart): Promise<void> {
  await flushDeletes();
  await api.copyMeeting(noteId, what);
}

export async function writeMeeting(noteId: string): Promise<void> {
  try {
    await flushDeletes();
    await api.writeMeeting(noteId);
  } catch (error) {
    tell(error);
  }
}
