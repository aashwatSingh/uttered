/** Six things to say. `demo/tests/engine.test.ts` holds what the engine makes of each. */
export const EXAMPLES: { id: string; title: string; said: string; app: "chat" | "email" | "notes" }[] = [
  { id: "fillers", title: "Fillers", app: "chat", said: "um so I I think we should uh ship it on friday" },
  { id: "backtrack", title: "Changing your mind", app: "chat", said: "let's meet on tuesday at 2 actually wednesday at 3" },
  { id: "list", title: "A list", app: "notes", said: "we need to number one fix the login number two update the docs number three email the team" },
  { id: "numbers", title: "Numbers and dates", app: "notes", said: "the launch is on march third at nine thirty am and tickets are twenty five dollars" },
  { id: "punctuation", title: "Spoken punctuation", app: "email", said: "hi priya comma new paragraph thanks for the notes period new paragraph best comma new line sam" },
  { id: "snippet", title: "Snippets and your words", app: "email", said: "shivawn can book a time at my calendar link" },
];
