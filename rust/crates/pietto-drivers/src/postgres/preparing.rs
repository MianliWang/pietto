//! `psycopg._preparing.PrepareManager`: which executions prepare a named
//! statement (`_pg3_<n>`), with the default `prepare_threshold=5` and
//! `prepared_max=100`.

/// `(query bytes, parameter oids)`: `PrepareManager.key`.
pub type Key = (Vec<u8>, Vec<u32>);

/// `psycopg._enums.Prepare`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prepare {
    /// Execute unprepared.
    No,
    /// Already prepared under the returned name.
    Yes,
    /// Prepare under the returned name, then execute.
    Should,
}

/// One result's (status, command status) as `_should_discard`/`_check_results` read them.
pub struct Outcome<'a> {
    /// `PGresult.status`.
    pub status: i32,
    /// `PGresult.command_status`.
    pub command_status: Option<&'a [u8]>,
}

/// A name to `Close` (`Some`) or `DEALLOCATE ALL` (`None`), in order.
pub type Flush = Option<String>;

/// The manager's state; the ordered dicts are vectors (oldest first).
#[derive(Debug)]
pub struct PrepareManager {
    /// `prepare_threshold` (`None` disables preparation).
    pub prepare_threshold: Option<usize>,
    /// `prepared_max`.
    pub prepared_max: usize,
    counts: Vec<(Key, usize)>,
    names: Vec<(Key, String)>,
    prepared_idx: u64,
    to_flush: Vec<Flush>,
}

impl Default for PrepareManager {
    fn default() -> Self {
        Self {
            prepare_threshold: Some(5),
            prepared_max: 100,
            counts: Vec::new(),
            names: Vec::new(),
            prepared_idx: 0,
            to_flush: Vec::new(),
        }
    }
}

const COMMAND_OK: i32 = 1;
const TUPLES_OK: i32 = 2;

fn position<V>(entries: &[(Key, V)], key: &Key) -> Option<usize> {
    entries.iter().position(|(k, _)| k == key)
}

impl PrepareManager {
    /// `get(query, prepare)`.
    pub fn get(&mut self, key: &Key, prepare: Option<bool>) -> (Prepare, String) {
        let Some(threshold) = self.prepare_threshold else {
            return (Prepare::No, String::new());
        };
        if prepare == Some(false) {
            return (Prepare::No, String::new());
        }
        if let Some(i) = position(&self.names, key) {
            return (Prepare::Yes, self.names[i].1.clone());
        }
        let count = position(&self.counts, key).map_or(0, |i| self.counts[i].1);
        if count >= threshold || prepare == Some(true) {
            let name = format!("_pg3_{}", self.prepared_idx);
            self.prepared_idx += 1;
            (Prepare::Should, name)
        } else {
            (Prepare::No, String::new())
        }
    }

    /// `maybe_add_to_cache`: `true` when a new entry was added (the key to validate).
    pub fn maybe_add_to_cache(&mut self, key: &Key, prep: Prepare, name: &str) -> bool {
        if self.prepare_threshold.is_none() {
            return false;
        }
        if let Some(i) = position(&self.counts, key) {
            if prep == Prepare::Should {
                self.counts.remove(i);
                self.names.push((key.clone(), name.to_owned()));
            } else {
                let mut entry = self.counts.remove(i);
                entry.1 += 1;
                self.counts.push(entry);
            }
            false
        } else if let Some(i) = position(&self.names, key) {
            let entry = self.names.remove(i);
            self.names.push(entry);
            false
        } else {
            if prep == Prepare::Should {
                self.names.push((key.clone(), name.to_owned()));
            } else {
                self.counts.push((key.clone(), 1));
            }
            true
        }
    }

    fn should_discard(&mut self, prep: Prepare, results: &[Outcome<'_>]) -> bool {
        if !self.names.is_empty() || prep == Prepare::Should {
            for result in results {
                if result.status != COMMAND_OK {
                    continue;
                }
                if let Some(status) = result.command_status.filter(|s| !s.is_empty())
                    && clears(status)
                {
                    return self.clear();
                }
            }
        }
        false
    }

    /// `validate(key, prep, name, results)`.
    pub fn validate(&mut self, key: &Key, prep: Prepare, results: &[Outcome<'_>]) {
        if self.should_discard(prep, results) {
            return;
        }
        let ok = results.len() == 1
            && (results[0].status == COMMAND_OK || results[0].status == TUPLES_OK);
        if ok {
            self.rotate();
        } else {
            if let Some(i) = position(&self.names, key) {
                self.names.remove(i);
            }
            if let Some(i) = position(&self.counts, key) {
                self.counts.remove(i);
            }
        }
    }

    fn rotate(&mut self) {
        if self.counts.len() > self.prepared_max {
            self.counts.remove(0);
        }
        if self.names.len() > self.prepared_max {
            let (_, name) = self.names.remove(0);
            self.to_flush.push(Some(name));
        }
    }

    /// `clear()`.
    pub fn clear(&mut self) -> bool {
        self.counts.clear();
        if self.names.is_empty() {
            false
        } else {
            self.names.clear();
            self.to_flush.clear();
            self.to_flush.push(None);
            true
        }
    }

    /// The pending maintenance commands, oldest first (`maintain_gen` drains them).
    pub fn take_flush(&mut self) -> Vec<Flush> {
        std::mem::take(&mut self.to_flush)
    }
}

/// `^(?:DROP|ALTER|ROLLBACK|DISCARD ALL|DEALLOCATE ALL)\b` on the command status.
fn clears(status: &[u8]) -> bool {
    for word in [
        &b"DROP"[..],
        b"ALTER",
        b"ROLLBACK",
        b"DISCARD ALL",
        b"DEALLOCATE ALL",
    ] {
        if let Some(rest) = status.strip_prefix(word) {
            let boundary = rest
                .first()
                .is_none_or(|&c| !(c.is_ascii_alphanumeric() || c == b'_'));
            if boundary {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(q: &str) -> Key {
        (q.as_bytes().to_vec(), vec![])
    }

    #[test]
    fn threshold_prepares_the_sixth_execution() {
        let mut m = PrepareManager::default();
        let k = key("SELECT 1");
        let ok = [Outcome {
            status: TUPLES_OK,
            command_status: Some(b"SELECT 1"),
        }];
        for _ in 0..5 {
            let (p, n) = m.get(&k, None);
            assert_eq!(p, Prepare::No);
            if m.maybe_add_to_cache(&k, p, &n) {
                m.validate(&k, p, &ok);
            }
        }
        let (p, n) = m.get(&k, None);
        assert_eq!((p, n.as_str()), (Prepare::Should, "_pg3_0"));
        assert!(!m.maybe_add_to_cache(&k, p, &n));
        assert_eq!(m.get(&k, None), (Prepare::Yes, "_pg3_0".to_owned()));
        let rollback = [Outcome {
            status: COMMAND_OK,
            command_status: Some(b"ROLLBACK"),
        }];
        let other = key("ROLLBACK");
        let (p, n) = m.get(&other, None);
        assert!(m.maybe_add_to_cache(&other, p, &n));
        m.validate(&other, p, &rollback);
        assert_eq!(m.take_flush(), vec![None]);
        assert_eq!(m.get(&k, None).0, Prepare::No);
        assert!(clears(b"DROP TABLE") && !clears(b"DROPPED") && clears(b"DEALLOCATE ALL"));
    }
}
