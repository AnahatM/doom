//! What it costs to read a statement. The engine counts the steps in which it carries one out, and hardly any of
//! the work before that, which can be much longer: a view of views is a short text.

use super::{works_with_rows, Db};
use crate::doom::{doom, Doom, Res, FUEL};
use doom_code::sql::{reach, Reach, Sizes};
use std::rc::Rc;
use std::sync::atomic::Ordering;

const UNREADABLE: Doom = doom("R050", "database could not be read");

/// Words that cost nothing. Most statements have fewer, with the tables that they name.
const FREE: u64 = 256;
/// Words for one unit of fuel, and how many of them there can be before each of the others costs one.
const WORDS: u64 = 32;
const MANY: u64 = 1_024;
/// Fuel for a statement that changes the tables, after which much has to be read again.
const CHANGE: u64 = 50;
/// How much less a statement costs that was read before.
const READY: u64 = 64;
/// Words that the names in a statement can stand for, beside its own. The engine has a limit for this too, and can
/// take many seconds to find out that it is reached.
pub(super) const MOST: u64 = 50_000;
/// The same for all triggers that a change sets off, and for everything in the database, which a new name of a table
/// or column makes the engine read. None of these multiplies the others.
const MOST_OF_ALL: u64 = 4 * MOST;
pub(super) const TOO_MANY_NAMES: Doom =
    doom("R050", "a statement has too many FROM clause terms, once each view is put in its place");

/// The fuel for reading so many words.
pub(super) fn price(words: u64) -> u64 {
    (words.saturating_sub(FREE) / WORDS).saturating_add(words.saturating_sub(MANY))
}

impl Db {
    /// Pays for reading so many words, before anybody reads them.
    pub(super) fn pay(&self, words: u64) -> Res<()> {
        self.burn(price(words))
    }

    fn burn(&self, fuel: u64) -> Res<()> {
        let left = self.fuel.load(Ordering::Relaxed).checked_sub(fuel);
        self.fuel.store(left.unwrap_or(0), Ordering::Relaxed);
        left.map(drop).ok_or(FUEL)
    }

    /// The words of this statement with all that it names, and whether these are too many for the engine.
    pub(super) fn words(&self, sql: &str) -> Res<(u64, bool)> {
        let own = Sizes::default().of(sql);
        let sizes = match reach(sql) {
            Reach::Itself => return Ok((own, false)),
            Reach::Names => self.sizes()?,
            Reach::All => {
                let all = self.sizes()?.all();
                return Ok((own.saturating_add(all), all > MOST_OF_ALL));
            }
        };
        let (named, set_off) = (sizes.of(sql), sizes.set_off(sql));
        Ok((named.saturating_add(set_off), named.saturating_sub(own) > MOST || set_off > MOST_OF_ALL))
    }

    /// Pays for reading a statement of so many words. Whoever keeps it ready does not read it again, and pays what
    /// this gives for each run: the engine lays out all of it again.
    pub(super) fn pay_for(&self, sql: &str, words: u64) -> Res<u64> {
        self.pay(words)?;
        if works_with_rows(sql) {
            Ok(price(words) / READY)
        } else {
            self.burn(CHANGE).map(|()| 0)
        }
    }

    /// How much the names of tables and views stand for. After a change of the tables they are read again, as the
    /// engine does it, and this is paid too.
    pub(super) fn sizes(&self) -> Res<Rc<Sizes>> {
        const MADE: &str = "SELECT CASE type WHEN 'trigger' THEN tbl_name ELSE name END, sql FROM sqlite_schema \
                            WHERE sql IS NOT NULL AND type <> 'index' UNION ALL \
                            SELECT CASE type WHEN 'trigger' THEN tbl_name ELSE name END, sql FROM sqlite_temp_schema \
                            WHERE sql IS NOT NULL AND type <> 'index'";
        if let Some(sizes) = self.sizes.borrow().as_ref() {
            return Ok(sizes.clone());
        }
        let left = self.fuel.load(Ordering::Relaxed);
        let made = self.ours(|conn| {
            conn.prepare_cached(MADE)?.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
        });
        self.fuel.store(left, Ordering::Relaxed);
        let made: Vec<(String, String)> = made.map_err(|_| UNREADABLE)?;
        self.pay(Sizes::whole(&made))?;
        let sizes = Rc::new(Sizes::new(&made));
        self.sizes.replace(Some(sizes.clone()));
        Ok(sizes)
    }
}

#[cfg(test)]
mod tests {
    use super::price;

    #[test]
    fn a_usual_statement_costs_nothing() {
        assert_eq!([0, 40, 256, 287, 288, 1_024].map(price), [0, 0, 0, 0, 1, 24]);
        assert!(price(1 << 20) > 200_000 && price(u64::MAX) == u64::MAX);
    }
}
