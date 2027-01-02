import type { Note } from "./types";

export type SaveState = "saved" | "waiting" | "saving" | "failed";

/**
 * Saves one note while it is being typed. Only one save runs at a time, the newest text always
 * wins, and a new note is created once even if several saves are asked for before it has an id.
 */
export class NoteSaver {
  private timer: ReturnType<typeof setTimeout> | undefined;
  private running: Promise<void> | null = null;
  private dirty = false;
  state: SaveState = "saved";

  constructor(
    public note: Note,
    private readonly send: (note: Note) => Promise<Note[]>,
    private readonly onChange: (saver: NoteSaver, notes: Note[] | null) => void,
    private readonly delay = 400,
  ) {}

  edit(change: Partial<Pick<Note, "title" | "body" | "pinned">>) {
    this.note = { ...this.note, ...change };
    this.dirty = true;
    this.move("waiting");
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.flush(), this.delay);
  }

  /** Thrown away before it ever had an id: nothing is tried again. */
  discard() {
    clearTimeout(this.timer);
    this.dirty = false;
  }

  /** Saves whatever is waiting now. Resolves when nothing is left to save. */
  flush(): Promise<void> {
    clearTimeout(this.timer);
    this.running ??= this.loop().finally(() => {
      this.running = null;
    });
    return this.running;
  }

  private async loop() {
    while (this.dirty) {
      const sent = this.note;
      const isNew = !sent.id;
      // An empty new note is not worth keeping.
      if (isNew && !sent.title.trim() && !sent.body.trim()) {
        this.dirty = false;
        this.move("saved");
        return;
      }
      this.dirty = false;
      this.move("saving");
      try {
        const notes = await this.send(sent);
        if (isNew) {
          const made = newest(notes, sent);
          if (made) this.note = { ...this.note, id: made.id };
        }
        this.move(this.dirty ? "waiting" : "saved", notes);
      } catch {
        this.dirty = true;
        this.move("failed");
        clearTimeout(this.timer);
        this.timer = setTimeout(() => void this.flush(), 4000);
        return;
      }
    }
  }

  private move(state: SaveState, notes: Note[] | null = null) {
    this.state = state;
    this.onChange(this, notes);
  }
}

/** The list comes back without saying which note was made: it is the latest one with our words. */
function newest(notes: Note[], sent: Note): Note | undefined {
  const same = notes.filter((n) => n.title === sent.title && n.body === sent.body);
  return (same.length ? same : notes).reduce<Note | undefined>((top, n) => (!top || n.updatedAt > top.updatedAt ? n : top), undefined);
}

export function sortNotes(notes: Note[]): Note[] {
  return [...notes].sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updatedAt - a.updatedAt);
}

export const noteName = (n: Pick<Note, "title" | "body">) => n.title.trim() || n.body.trim().split("\n")[0]?.slice(0, 80) || "New note";
