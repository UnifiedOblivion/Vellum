//! Deletes that are waiting on their Undo.
//!
//! Deleting a dictation or a note takes it off the screen at once and offers Undo for a few
//! seconds (`src/lib/undo.ts`); the row itself goes only when that time is up. The page tells
//! this module about each one as it starts, so the delete also goes through when the window or
//! the app goes away first. Every way out calls [`Registry::commit_all`]: closing the main
//! window (its × button, Alt+F4, the taskbar's Close window), Quit in the tray menu, the
//! restart into an update, and Windows shutting down or signing out.
//!
//! The one case that does not is a crash, or the process being killed (End task, a power cut):
//! this list lives in memory, so a delete still waiting then never happened and the entry is
//! back at the next launch. That errs on the side of keeping the user's words.
//!
//! While a delete waits, its row is left out of History's counts, so the numbers on screen
//! match the list.
//!
//! This list, not the page, decides what a way out deletes, and the page keeps in step with it
//! at both edges. A row leaves the screen only after [`Registry::add`] has answered, and Undo
//! puts it back only after [`Registry::drop_one`] has answered true. A way out holds the list
//! for as long as it is deleting, so an Undo is either ahead of it (the row is kept) or behind
//! it (the answer is false and the page does not put the row back). What is left is the same
//! instant, and there the list wins:
//!
//! - Delete was pressed and the way out came before the page had the answer: the row is
//!   deleted, as asked, though its Undo was never on screen.
//! - Undo was pressed and the way out came before the Undo reached this list: the row is
//!   deleted, and the page had not put it back.
//!
//! A way out can also end with the app still open (the installer for an update that did not
//! start). The page is told which deletes it took (`vellum://deletes-done`), and drops their
//! toasts, so it never offers to undo a row that is gone.

use crate::history::History;
use crate::recall::Recall;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    History,
    Note,
}

/// One delete that has been shown but not carried out. `created` is the row's own creation
/// stamp: the delete only removes the row that still carries it, never another row that has
/// since been given the same id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Waiting {
    pub kind: Kind,
    pub id: i64,
    pub created: String,
}

/// What one way out did: the deletes it took off the list (what the page is told), and how many
/// rows that removed.
#[derive(Debug, Default)]
pub struct Out {
    pub taken: Vec<Waiting>,
    pub deleted: usize,
}

#[derive(Default)]
pub struct Registry(Mutex<Vec<Waiting>>);

/// The app's own list. Tests make their own [`Registry`].
pub static WAITING: Registry = Registry::new();

impl Registry {
    pub const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    /// A delete was shown. One per row: asking again replaces the first.
    pub fn add(&self, w: Waiting) {
        let mut list = self.0.lock();
        list.retain(|x| !(x.kind == w.kind && x.id == w.id));
        list.push(w);
    }

    /// Undo, or the delete was carried out by the page itself. True when it was waiting, and
    /// then no way out will delete the row. False for an Undo means a way out already has.
    pub fn drop_one(&self, kind: Kind, id: i64) -> bool {
        let mut list = self.0.lock();
        let before = list.len();
        list.retain(|x| !(x.kind == kind && x.id == id));
        list.len() != before
    }

    /// Everything of one kind went another way (Clear history).
    pub fn drop_kind(&self, kind: Kind) {
        self.0.lock().retain(|x| x.kind != kind);
    }

    /// The rows of one kind that are waiting, for leaving them out of a count.
    pub fn ids(&self, kind: Kind) -> Vec<i64> {
        self.0.lock().iter().filter(|x| x.kind == kind).map(|x| x.id).collect()
    }

    /// Carry out every waiting delete, and remove the recordings that went with them. Safe to
    /// call from every way out: a second call finds nothing. The list is held until the rows
    /// are gone, so an Undo that answers true came before this and one that answers false came
    /// after; neither store asks for this list while it holds its own lock.
    pub fn commit_all(&self, history: &History, recall: &Recall) -> Out {
        let mut list = self.0.lock();
        let taken = std::mem::take(&mut *list);
        let mut deleted = 0;
        for w in &taken {
            match w.kind {
                Kind::History => {
                    let (gone, audio) = history.delete_made(w.id, &w.created);
                    if let Some(p) = audio {
                        let _ = std::fs::remove_file(p);
                    }
                    deleted += gone as usize;
                }
                Kind::Note => deleted += recall.delete_note_made(w.id, &w.created) as usize,
            }
        }
        Out { taken, deleted }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Entry;

    fn history_with(texts: &[&str]) -> (History, Vec<Entry>) {
        let h = History::memory();
        let ids: Vec<i64> = texts.iter().map(|t| h.insert(&Entry { mode: "dictate".into(), text: (*t).into(), raw: (*t).into(), status: "ok".into(), ..Default::default() })).collect();
        let rows = ids.iter().map(|id| h.get(*id).unwrap()).collect();
        (h, rows)
    }

    #[test]
    fn every_waiting_delete_goes_through_at_the_way_out() {
        let (h, rows) = history_with(&["keep me", "delete me"]);
        let r = Recall::memory();
        let note = r.add_note("Old list", "x", "note", "");
        let kept = r.add_note("Kept", "y", "note", "");
        let reg = Registry::new();
        reg.add(Waiting { kind: Kind::History, id: rows[1].id, created: rows[1].created_at.clone() });
        reg.add(Waiting { kind: Kind::Note, id: note, created: r.note(note).unwrap().created });

        assert_eq!(reg.commit_all(&h, &r).deleted, 2);
        assert!(h.get(rows[1].id).is_none());
        assert!(h.get(rows[0].id).is_some());
        assert!(r.note(note).is_none());
        assert!(r.note(kept).is_some());
        // A second way out (the window closed, then Quit) finds nothing left to do.
        let again = reg.commit_all(&h, &r);
        assert_eq!((again.deleted, again.taken.len()), (0, 0));
        assert!(reg.ids(Kind::History).is_empty());
    }

    /// A way out the app can survive (an update whose installer did not start): the page is told
    /// which deletes it took, by kind and id, and an Undo that comes after it is told no.
    #[test]
    fn a_way_out_names_what_it_took_and_a_later_undo_is_told_no() {
        let (h, rows) = history_with(&["deleted on the way out", "undone in time"]);
        let r = Recall::memory();
        let note = r.add_note("Old list", "x", "note", "");
        let reg = Registry::new();
        reg.add(Waiting { kind: Kind::History, id: rows[0].id, created: rows[0].created_at.clone() });
        reg.add(Waiting { kind: Kind::History, id: rows[1].id, created: rows[1].created_at.clone() });
        reg.add(Waiting { kind: Kind::Note, id: note, created: r.note(note).unwrap().created });
        // Undo ahead of the way out: the row is kept, and the page may put it back.
        assert!(reg.drop_one(Kind::History, rows[1].id));

        let out = reg.commit_all(&h, &r);
        assert_eq!(out.deleted, 2);
        let told = serde_json::to_value(&out.taken).unwrap();
        assert_eq!(told[0]["kind"], "history");
        assert_eq!(told[0]["id"], rows[0].id);
        assert_eq!(told[1]["kind"], "note");
        assert_eq!(told[1]["id"], note);
        assert_eq!(told.as_array().unwrap().len(), 2);
        assert!(h.get(rows[1].id).is_some());

        // Undo behind it: false, so the page does not put back a row that is gone.
        assert!(!reg.drop_one(Kind::History, rows[0].id));
        assert!(!reg.drop_one(Kind::Note, note));
        assert!(h.get(rows[0].id).is_none());
    }

    #[test]
    fn undo_takes_a_delete_off_the_list() {
        let (h, rows) = history_with(&["undone", "deleted"]);
        let r = Recall::memory();
        let reg = Registry::new();
        for e in &rows {
            reg.add(Waiting { kind: Kind::History, id: e.id, created: e.created_at.clone() });
        }
        assert_eq!(reg.ids(Kind::History), [rows[0].id, rows[1].id]);
        assert!(reg.drop_one(Kind::History, rows[0].id));
        assert!(!reg.drop_one(Kind::History, rows[0].id));
        assert!(!reg.drop_one(Kind::Note, rows[1].id));

        assert_eq!(reg.commit_all(&h, &r).deleted, 1);
        assert!(h.get(rows[0].id).is_some());
        assert!(h.get(rows[1].id).is_none());
    }

    #[test]
    fn asking_twice_for_one_row_keeps_one_delete() {
        let reg = Registry::new();
        reg.add(Waiting { kind: Kind::Note, id: 7, created: "a".into() });
        reg.add(Waiting { kind: Kind::Note, id: 7, created: "b".into() });
        reg.add(Waiting { kind: Kind::History, id: 7, created: "c".into() });
        assert_eq!(reg.ids(Kind::Note), [7]);
        assert_eq!(reg.ids(Kind::History), [7]);
    }

    #[test]
    fn clear_history_drops_only_history_deletes() {
        let reg = Registry::new();
        reg.add(Waiting { kind: Kind::History, id: 1, created: "a".into() });
        reg.add(Waiting { kind: Kind::Note, id: 2, created: "b".into() });
        reg.drop_kind(Kind::History);
        assert!(reg.ids(Kind::History).is_empty());
        assert_eq!(reg.ids(Kind::Note), [2]);
    }

    /// The finding this guards against: the user deletes the newest note, and while its Undo is
    /// still showing the assistant deletes that note and takes another. The waiting delete must
    /// not remove the new one.
    #[test]
    fn a_waiting_delete_never_removes_a_note_made_since() {
        let r = Recall::memory();
        let (h, _) = history_with(&[]);
        let first = r.add_note("Shopping", "milk", "note", "");
        let stamp = r.note(first).unwrap().created;
        let reg = Registry::new();
        reg.add(Waiting { kind: Kind::Note, id: first, created: stamp });

        assert!(r.delete_note(first));
        let second = r.add_note("Packing", "socks", "note", "");
        assert_ne!(second, first, "a deleted note's id is not given out again");

        assert_eq!(reg.commit_all(&h, &r).deleted, 0);
        assert_eq!(r.note(second).unwrap().title, "Packing");
    }

    #[test]
    fn the_kind_reads_as_the_page_sends_it() {
        assert_eq!(serde_json::from_str::<Kind>("\"history\"").unwrap(), Kind::History);
        assert_eq!(serde_json::from_str::<Kind>("\"note\"").unwrap(), Kind::Note);
        assert!(serde_json::from_str::<Kind>("\"style\"").is_err());
    }
}
