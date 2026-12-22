//! Chapters a title's list lacks: numbers passed over, and chapters the source removed.
//! Numbers lie in many ways, so a gap is only named where nothing speaks against it.

use crate::{
    error::Result,
    titles::{ChapterView, Member},
};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::{BTreeSet, HashSet};

/// Whole chapter numbers no chapter of the title covers.
#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
pub struct Gap {
    pub from: i64,
    pub to: i64,
    /// The reader said these are not missing.
    pub hidden: bool,
}

/// Chapters the source stopped listing, and nothing else in the list stands in for.
#[derive(Serialize, PartialEq, Debug)]
pub struct Removed {
    pub count: usize,
    /// The numbers of those that have one, in order.
    pub numbers: Vec<f64>,
    /// When the last of them went.
    pub at: i64,
}

/// A gap up to this long is believed whatever the title's length; a longer one only when
/// the title has as many chapters as the gap. Numbers made of dates jump further.
const BELIEVED: i64 = 50;
/// The most chapters one upload is taken to hold: "Chapters 41-43".
const MOST_IN_ONE: i64 = 20;

/// The last chapter an upload holds: 43 for number 41 named "Ch. 41-43", else its own.
fn last_in(number: f64, name: &str) -> i64 {
    let own = number.floor() as i64;
    let digits = own.to_string();
    let mut rest = name;
    while let Some(at) = rest.find(&digits) {
        // Not the end of another number: the 5 of "15" or of "7.5".
        let whole = !rest[..at].trim_end_matches('.').ends_with(|c: char| c.is_ascii_digit());
        rest = &rest[at + digits.len()..];
        let Some(after) = rest.trim_start().strip_prefix(['-', '–', '—', '~', '+', '&']) else { continue };
        let after = after.trim_start().trim_start_matches(|c: char| c.is_alphabetic() || c == '.' || c == ' ');
        let end = after.find(|c: char| !c.is_ascii_digit()).unwrap_or(after.len());
        match after[..end].parse::<i64>() {
            Ok(last) if whole && last > own && last - own < MOST_IN_ONE => return last,
            _ => {}
        }
    }
    own
}

/// The gaps in a title's list. A number any upload or any season has is there, so numbering
/// that starts again for a season names only what every season lacks. A list where many
/// chapters have no number says nothing, and neither does a gap with such a chapter in it.
pub(crate) fn find(chapters: &[ChapterView]) -> Vec<Gap> {
    let unnumbered = chapters.iter().filter(|c| c.number < 0.0).count();
    if unnumbered * 4 > chapters.len() {
        return Vec::new();
    }
    let mut there = BTreeSet::new();
    for chapter in chapters.iter().filter(|c| c.number >= 0.0) {
        there.extend(chapter.number.floor() as i64..=last_in(chapter.number, &chapter.name));
    }
    let believed = BELIEVED.max(there.len() as i64);
    let mut gaps = Vec::new();
    // Chapter 0 is a prologue: a list that starts at 1 lacks nothing.
    let mut before = 0;
    for &number in &there {
        if number - before > 1 && number - before - 1 <= believed && !nameless_between(chapters, before, number) {
            gaps.push(Gap { from: before + 1, to: number - 1, hidden: false });
        }
        before = number;
    }
    gaps
}

/// Whether a chapter with no number stands between two numbers in the source's order.
fn nameless_between(chapters: &[ChapterView], low: i64, high: i64) -> bool {
    let place = |number: i64| chapters.iter().position(|c| c.number >= 0.0 && c.number.floor() as i64 == number);
    let Some(high) = place(high) else { return false };
    // Below the lowest number, what the source lists after it is between: the newest come first.
    let low = place(low).unwrap_or(chapters.len());
    let (from, to) = (low.min(high), low.max(high));
    chapters[from..to].iter().any(|c| c.number < 0.0)
}

/// The gaps of a title, those the reader said are none marked as such.
pub(crate) fn of_title(conn: &Connection, id: i64, chapters: &[ChapterView]) -> Result<Vec<Gap>> {
    let mut gaps = find(chapters);
    if gaps.is_empty() {
        return Ok(gaps);
    }
    let mut stmt = conn.prepare_cached("SELECT first, last FROM gaps_hidden WHERE manga_id = ?1")?;
    let hidden = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<(i64, i64)>>>()?;
    for gap in &mut gaps {
        // What is left of a gap once some of it came is still what was put away.
        gap.hidden = hidden.iter().any(|(first, last)| *first <= gap.from && gap.to <= *last);
    }
    Ok(gaps)
}

/// Says that the chapters `from` to `to` are not missing, or takes that back.
pub(crate) fn hide(conn: &Connection, id: i64, from: i64, to: i64, hidden: bool) -> Result<()> {
    if hidden {
        conn.execute("INSERT OR IGNORE INTO gaps_hidden (manga_id, first, last) SELECT id, ?2, ?3 FROM manga WHERE id = ?1", params![id, from, to])?;
    } else {
        conn.execute("DELETE FROM gaps_hidden WHERE manga_id = ?1 AND first <= ?2 AND last >= ?3", params![id, from, to])?;
    }
    Ok(())
}

/// The gap reading passes over from one chapter to the next, when there is one.
pub(crate) fn between(gaps: &[Gap], from: f64, to: f64) -> Option<Gap> {
    if from < 0.0 || to < 0.0 {
        return None;
    }
    gaps.iter().find(|gap| !gap.hidden && gap.from as f64 > from && (gap.to as f64) < to.floor()).copied()
}

/// What the title's sources removed since the reader last put the note away. A chapter whose
/// number is still in the list, by another group or from another source, is not gone.
pub(crate) fn removed(conn: &Connection, id: i64, members: &[Member], chapters: &[ChapterView]) -> Result<Option<Removed>> {
    let mut stmt = conn.prepare_cached(
        "SELECT l.at, l.left_at FROM chapters_left l
         WHERE l.manga_id = ?1 AND l.left_at > (SELECT removed_seen FROM manga WHERE id = ?2)",
    )?;
    let mut left: Vec<(String, i64)> = Vec::new();
    for member in members {
        left.extend(stmt.query_map([member.id, id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    if left.is_empty() {
        return Ok(None);
    }
    let here: HashSet<String> = chapters.iter().map(|c| crate::titles::left_key(c.number, &c.name, None).0).collect();
    left.retain(|(at, _)| !here.contains(at));
    let Some(at) = left.iter().map(|(_, when)| *when).max() else { return Ok(None) };
    let gone: BTreeSet<String> = left.into_iter().map(|(at, _)| at).collect();
    let mut numbers: Vec<f64> = gone.iter().filter_map(|at| at.strip_prefix('n')?.parse::<i64>().ok()).map(|n| n as f64 / 100.0).collect();
    numbers.sort_by(f64::total_cmp);
    Ok(Some(Removed { count: gone.len(), numbers, at }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A list as a source gives it, the newest first: numbers, or a name after a number.
    fn list(chapters: &[(f64, &str)]) -> Vec<ChapterView> {
        chapters
            .iter()
            .enumerate()
            .map(|(k, (number, name))| ChapterView { id: k as i64 + 1, number: *number, name: (*name).into(), ..Default::default() })
            .collect()
    }

    fn gaps(chapters: &[(f64, &str)]) -> Vec<(i64, i64)> {
        find(&list(chapters)).iter().map(|gap| (gap.from, gap.to)).collect()
    }

    #[test]
    fn numbers_passed_over_are_gaps() {
        assert_eq!(gaps(&[(6.0, ""), (5.5, ""), (3.0, ""), (2.0, ""), (1.0, "")]), [(4, 4)], "5.5 is of chapter 5");
        assert_eq!(gaps(&[(9.0, ""), (5.0, ""), (4.0, "")]), [(1, 3), (6, 8)]);
        assert_eq!(gaps(&[(3.0, ""), (2.0, ""), (1.0, "")]), []);
        assert_eq!(gaps(&[(2.0, ""), (1.0, ""), (0.0, "")]), []);
        assert_eq!(gaps(&[]), []);
    }

    #[test]
    fn numbers_that_mislead_are_no_gaps() {
        assert_eq!(gaps(&[(44.0, ""), (41.0, "Vol.5 Ch. 41-43"), (40.0, "")]).last(), Some(&(1, 39)), "one upload holds three");
        assert_eq!(gaps(&[(3.0, "S2 3"), (2.0, "S2 2"), (1.0, "S2 1"), (3.0, "S1 3"), (2.0, "S1 2"), (1.0, "S1 1")]), [], "each season counts from 1");
        assert_eq!(gaps(&[(4.0, ""), (-1.0, "Side story"), (2.0, ""), (1.0, ""), (0.0, "")]), [], "the unnumbered one may be it");
        assert_eq!(gaps(&[(20260102.0, ""), (20251201.0, "")]), [], "dates");
        assert_eq!(gaps(&[(9.0, ""), (-1.0, "a"), (-1.0, "b"), (1.0, "")]), [], "half have no number");
    }

    #[test]
    fn an_upload_of_several_chapters() {
        for (number, name, last) in [
            (41.0, "Chapter 41-43", 43),
            (41.0, "Ch.41 – Ch.43", 43),
            (41.0, "41~42 The End", 42),
            (5.0, "Chapter 5 - 100 Days", 5),
            (5.0, "Chapter 15-16", 5),
            (5.0, "Chapter 5: A - 7", 5),
            (7.5, "Chapter 7.5", 7),
        ] {
            assert_eq!(last_in(number, name), last, "{name}");
        }
    }

    #[test]
    fn reading_on_over_a_gap() {
        let gaps = [Gap { from: 1, to: 2, hidden: false }, Gap { from: 5, to: 6, hidden: false }, Gap { from: 9, to: 9, hidden: true }];
        assert_eq!(between(&gaps, 4.5, 7.0), Some(gaps[1]));
        assert_eq!(between(&gaps, 3.0, 4.0), None);
        assert_eq!(between(&gaps, 8.0, 10.0), None, "said not to be missing");
        assert_eq!(between(&gaps, 4.0, -1.0), None);
    }
}
