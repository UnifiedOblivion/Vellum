import { emit } from "@tauri-apps/api/event";
import { api, type Entry, type Note } from "./api";

/** Keep an assistant answer as a note: what you asked becomes its title, the answer its body.
 *  The Notes page hears about it the same way it hears about a note the assistant took. */
export async function saveAnswer(e: Pick<Entry, "raw" | "text">): Promise<Note | null> {
  const asked = e.raw.trim().replace(/\s+/g, " ");
  const short = asked.length > 80 ? `${asked.slice(0, 77).trimEnd()}…` : asked;
  const title = short ? short[0].toUpperCase() + short.slice(1) : "Answer";
  const note = await api.noteAdd(title, e.text.trim());
  if (note) await emit("vellum://notes", note.id).catch(() => {});
  return note;
}
