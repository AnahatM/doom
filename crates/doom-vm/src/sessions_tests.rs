#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![allow(clippy::single_range_in_vec_init)]

use super::*;
use crate::tests::Dir;
use std::fs::{self, OpenOptions};

fn open(path: &Path) -> Arc<File> {
    let mut options = OpenOptions::new();
    Arc::new(options.read(true).write(true).create(true).truncate(false).open(path).unwrap())
}

fn last(path: &Path) -> Res<Option<String>> {
    Store::open(&open(path)).map(|(_, texts)| texts.into_iter().next())
}

#[test]
fn the_last_state_is_the_one_that_counts() {
    let dir = Dir::new("sessions-last");
    let path = dir.0.join("s");
    assert_eq!(last(&path), Ok(None));
    // If the server stopped before it wrote anything, the file is still known and still new.
    assert_eq!((last(&path), fs::metadata(&path).unwrap().len()), (Ok(None), head(1, "").len() as u64));
    // Longer and shorter ones, also over more than one block, each found by whoever opens the file next.
    for (n, length) in [1, 5_000, 20, 9_000, 9_001, 30_000, 1, 1, 4_096, 12_000].into_iter().enumerate() {
        let (mut store, _) = Store::open(&open(&path)).unwrap();
        for part in ["first", "second", "third"] {
            let text = format!("{n}{part}{}", "x".repeat(length));
            store.write(&text).unwrap();
            assert_eq!(last(&path), Ok(Some(text)));
        }
    }
    assert!(fs::metadata(&path).unwrap().len() < 200_000);
}

/// The computer can stop at any moment, and by then the system may have written any part of what it was given:
/// first of the text, and of the line before it when the text is there.
#[test]
fn a_crash_leaves_the_old_state_or_the_new_one() {
    let dir = Dir::new("sessions-crash");
    let path = dir.0.join("s");
    let mut state = 1_000;
    for n in 0..12 {
        let old = format!("old{n}{}", "o".repeat(state));
        state = state * 7 % 11_003;
        let new = format!("new{n}{}", "n".repeat(state));
        Store::open(&open(&path)).unwrap().0.write(&old).unwrap();
        let mut before = fs::read(&path).unwrap();
        let (mut store, _) = Store::open(&open(&path)).unwrap();
        store.write(&new).unwrap();
        let after = fs::read(&path).unwrap();
        before.resize(after.len(), 0);
        let text = store.end - new.len()..store.end;
        let line = store.begin..text.start;
        let mut with_text = before.clone();
        with_text[text.clone()].copy_from_slice(&after[text.clone()]);
        for (what, from, place) in [("text", &before, text), ("line", &with_text, line)] {
            for part in 0..=40 {
                // The beginning of it has arrived, or the end of it, or one piece is missing.
                let cut = place.start + place.len() * part / 40;
                let gap = cut..(cut + 512).min(place.end);
                for arrived in
                    [vec![place.start..cut], vec![cut..place.end], vec![place.start..cut, gap.end..place.end]]
                {
                    let mut bytes = from.clone();
                    arrived.into_iter().for_each(|r| bytes[r.clone()].copy_from_slice(&after[r]));
                    let whole = bytes == after;
                    let found = newest(&bytes).unwrap().2;
                    assert!(found == if whole { &new } else { &old }, "{n} {what} {part}: {found:.20}");
                }
            }
        }
        fs::write(&path, &after).unwrap();
    }
}

/// An older state would open sessions again that have ended, so it never takes the place of the newest one.
#[test]
fn a_damaged_state_is_not_replaced_by_the_one_before() {
    let dir = Dir::new("sessions-damaged");
    let path = dir.0.join("s");
    let (mut store, _) = Store::open(&open(&path)).unwrap();
    store.write(&"older".repeat(900)).unwrap();
    store.write(&"newest".repeat(900)).unwrap();
    let good = fs::read(&path).unwrap();
    let text = store.end - 5_400..store.end;
    for at in text {
        let mut bad = good.clone();
        bad[at] ^= 1;
        assert_eq!(newest(&bad), Err(BROKEN), "{at}");
    }
    fs::write(&path, &good[..good.len() - 1]).unwrap();
    assert_eq!(last(&path), Err(BROKEN));
    // What is left of the older one does not matter.
    let mut bad = good.clone();
    bad[1_000] ^= 1;
    fs::write(&path, &bad).unwrap();
    assert_eq!(last(&path).unwrap().unwrap().len(), 5_400);
}

#[test]
fn another_kind_of_file_is_refused_and_stays_as_it_is() {
    let dir = Dir::new("sessions-foreign");
    let path = dir.0.join("s");
    let mut good = head(1, "{}");
    good.push_str("{}");
    for bad in [
        b"x".to_vec(),
        b"SQLite format 3\0".to_vec(),
        vec![0; 10_000],
        good.replace("DOOM SESSIONS 1", "DOOM SESSIONS 2").into(),
        good.replace("{}", "[]").into(),
        good[..good.len() - 1].into(),
        [b" ", good.as_bytes()].concat(),
        vec![b'a'; 3 * MOST + 5 * BLOCK],
    ] {
        fs::write(&path, &bad).unwrap();
        assert_eq!(last(&path), Err(BROKEN), "{:.40}", String::from_utf8_lossy(&bad));
        assert_eq!(fs::read(&path).unwrap(), bad);
    }
    fs::write(&path, good).unwrap();
    assert_eq!(last(&path), Ok(Some("{}".into())));
}

#[test]
fn more_than_there_is_room_for_is_an_error_and_changes_nothing() {
    let dir = Dir::new("sessions-large");
    let path = dir.0.join("s");
    let (mut store, _) = Store::open(&open(&path)).unwrap();
    store.write("small").unwrap();
    assert!(store.write(&"x".repeat(MOST + 1)).is_err());
    assert_eq!(last(&path), Ok(Some("small".into())));
    // The largest one can follow itself for ever, and is read again.
    for _ in 0..4 {
        store.write(&"y".repeat(MOST)).unwrap();
    }
    assert_eq!(last(&path).unwrap().unwrap().len(), MOST);
}

/// Somebody who may join with names of their own choice cannot fill the file.
#[test]
fn a_few_hundred_people_fit_into_the_file() {
    let mut logins = Logins::default();
    let now = Instant::now();
    for person in 0..600 {
        // Letters that take twelve bytes each in the file, and the longest name that an account can have.
        let first = char::from_u32(0x20000 + person).unwrap();
        let name = format!("{first}{}", "\u{20000}".repeat(255));
        assert_eq!(doom_code::accounts::name(&name).as_ref(), Some(&name));
        logins.each_browser_of(&name, now);
    }
    let text = canonical(&logins.saved(now, wall().unwrap())).unwrap();
    assert!(text.len() <= MOST, "{} bytes, and there is room for {MOST}", text.len());
}

fn all(path: &Path) -> Res<Vec<String>> {
    Store::open(&open(path)).map(|(_, texts)| texts)
}

/// A file with a state and these records, where each record begins, and where the last one ends.
fn with_records(path: &Path, records: &[(&str, bool)]) -> (Vec<usize>, usize) {
    let _ = fs::remove_file(path);
    let (mut store, _) = Store::open(&open(path)).unwrap();
    // An older state behind, so that there is something where the next one goes.
    store.write(&"older".repeat(2_000)).unwrap();
    store.write("state").unwrap();
    let begin = |store: &mut Store, (text, firm): &(&str, bool)| {
        let at = store.end;
        store.append(text, *firm).unwrap();
        at
    };
    let begins = records.iter().map(|record| begin(&mut store, record)).collect();
    (begins, store.end)
}

#[test]
fn what_changed_is_read_again() {
    let dir = Dir::new("sessions-records");
    let path = dir.0.join("s");
    with_records(&path, &[("one", true), ("two", false), ("three", true)]);
    assert_eq!(all(&path).unwrap(), ["state", "one", "two", "three"]);
    // The next run goes on behind them, and a whole state ends them.
    let (mut store, _) = Store::open(&open(&path)).unwrap();
    store.append("four", false).unwrap();
    assert_eq!(all(&path).unwrap().len(), 5);
    store.write("new").unwrap();
    store.append("five", true).unwrap();
    assert_eq!(all(&path).unwrap(), ["new", "five"]);
    // There is an end to them.
    let mut records = 0;
    while !store.full(1_000) {
        store.append(&"x".repeat(1_000), false).unwrap();
        records += 1;
    }
    assert!((40..70).contains(&records), "{records}");
}

/// Whatever part of a record had arrived when the computer stopped, the file is still good, and it has everything
/// of which somebody was told.
#[test]
fn a_crash_leaves_a_record_out_or_has_all_of_it() {
    let dir = Dir::new("sessions-torn");
    let path = dir.0.join("s");
    for firm in [true, false] {
        let (begins, end) = with_records(&path, &[("one", true), ("two", firm)]);
        let after = fs::read(&path).unwrap();
        let (whole, text) = (begins[1]..end, end - 3);
        // A firm one gets its text first, and its line when that has arrived.
        let steps = if firm { vec![text..end, whole.start..text] } else { vec![whole.clone()] };
        let mut arrived = after.clone();
        arrived[whole.clone()].fill(0);
        for step in steps {
            for n in step.clone() {
                for part in [step.start..n, n..step.end] {
                    let mut bytes = arrived.clone();
                    bytes[part.clone()].copy_from_slice(&after[part]);
                    fs::write(&path, &bytes).unwrap();
                    let found = all(&path).unwrap();
                    let expected: &[&str] =
                        if bytes == after { &["state", "one", "two"] } else { &["state", "one"] };
                    assert_eq!(found, expected, "{firm} {n}");
                }
            }
            arrived[step.clone()].copy_from_slice(&after[step]);
        }
    }
}

/// Without a record, a session that ended would go on.
#[test]
fn a_damaged_record_is_not_left_out() {
    let dir = Dir::new("sessions-record");
    let path = dir.0.join("s");
    let (begins, end) = with_records(&path, &[("one", true), ("two", false), ("three", true)]);
    let good = fs::read(&path).unwrap();
    for at in begins[0]..begins[2] {
        let mut bad = good.clone();
        bad[at] ^= 1;
        fs::write(&path, &bad).unwrap();
        assert_eq!(all(&path), Err(BROKEN), "{at}");
    }
    for at in end - 5..end {
        let mut bad = good.clone();
        bad[at] ^= 1;
        fs::write(&path, &bad).unwrap();
        assert_eq!(all(&path), Err(BROKEN), "{at}");
    }
}

#[test]
fn a_file_that_cannot_be_used_is_told() {
    let dir = Dir::new("sessions-refused");
    let path = dir.0.join("s");
    last(&path).unwrap();
    let only = |options: &mut OpenOptions| Arc::new(options.open(&path).unwrap());
    // Without the right to read it.
    let written = Store::open(&only(OpenOptions::new().write(true))).err().unwrap();
    assert!(written.msg.contains("could not be read"), "{written:?}");
    // Without the right to write it, a log-in is not said to be saved.
    let (store, _) = Store::open(&only(OpenOptions::new().read(true))).unwrap();
    let (judged, mut out, mut log) = (crate::tests::nothing(), Vec::new(), Vec::new());
    let m = crate::machine::machine(&judged, crate::Config::default(), &mut out, &mut log);
    assert!(m.shared.store.set(Mutex::new(store)).is_ok());
    held(&m.shared.logins).unwrap().start("ann", "hash", Instant::now()).unwrap();
    assert_eq!(m.shared.save_logins(), Err(UNSAVED));
    drop(m);
    // One that is far too long is not ours, and is not read to its end.
    open(&path).set_len((3 * MOST + 2 * MOST_CHANGES + 4 * BLOCK + 1) as u64).unwrap();
    assert_eq!(last(&path), Err(BROKEN));
}

/// A program without a log-in has no sessions, so nobody writes into a file for them.
#[test]
fn a_program_without_a_log_in_keeps_no_sessions() {
    let dir = Dir::new("sessions-none");
    let path = dir.0.join("s");
    let sessions = Some(SessionFile { file: open(&path), path: path.clone() });
    let (judged, mut out, mut log) = (crate::tests::nothing(), Vec::new(), Vec::new());
    let config = crate::Config { sessions, ..crate::Config::default() };
    let mut m = crate::machine::machine(&judged, config, &mut out, &mut log);
    m.open_sessions().unwrap();
    assert_eq!(fs::metadata(&path).unwrap().len(), 0);
}
