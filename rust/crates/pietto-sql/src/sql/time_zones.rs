//! The SQL of `local(i, zone)` and `instant(ts, zone[, policy])` in a named zone, the same in a
//! single file and a project. It holds only conversions from UTC to local time, whose rules the
//! servers share; their own ways back differ in the hour that a zone skips or shows twice.
//!
//! No zone changes its offset twice within 48 hours (`scripts/gen_time_zones.py` tests it). So a
//! local time `x` has two candidates: `x` less the offset of a day before, and of a day after it.
//! A candidate is an instant of `x` where the zone shows `x` at it.
//!
//! A text marks each read of the operand as `<0>`. The first read always runs, so each later one
//! can stand without the guards of its own.

#![deny(clippy::panic, clippy::unwrap_used, clippy::expect_used)]

use pietto_ast::ast_nodes::DateTime;
use pietto_semantic::generated::time_zones::TIME_ZONES;

use crate::sql::failures::{
    INSTANT_OUT_OF_RANGE, LOCAL_TIME_DUPLICATE, LOCAL_TIME_MISSING, MYSQL_LOCAL_TIME_DUPLICATE,
    MYSQL_LOCAL_TIME_MISSING, MYSQL_TIME_ZONE_MISSING, MYSQL_ZONED_INSTANT_RAISE,
    MYSQL_ZONED_LOCAL_RAISE, TIMESTAMP_OUT_OF_RANGE, mysql_raise,
};
use crate::sql::postgres_durations::after_first;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneCall {
    /// `local(i, zone)`.
    Local,
    /// `instant(ts, zone)`: the first of two instants, and the later one for a skipped time.
    Earlier,
    /// The second of two instants, and the later one for a skipped time.
    Later,
    /// The one instant, else a failure.
    Raise,
}

/// A conversion in a listed zone other than `"UTC"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zoned {
    pub call: ZoneCall,
    pub zone: &'static str,
    /// The operand is a written time that no zone takes out of a range (`far_inside`).
    pub fits: bool,
    /// This is a further read of a conversion, whose failures the first one finds.
    pub again: bool,
}

impl Zoned {
    /// The conversion of `local` or of `instant` with this policy; None in `"UTC"`, and in a zone or
    /// with a policy that `check` refuses.
    #[must_use]
    pub fn new(callee: &str, zone: &str, policy: Option<&str>) -> Option<Self> {
        let call = match (callee, policy) {
            ("local", None) => ZoneCall::Local,
            ("instant", None | Some("earlier")) => ZoneCall::Earlier,
            ("instant", Some("later")) => ZoneCall::Later,
            ("instant", Some("raise")) => ZoneCall::Raise,
            _ => return None,
        };
        let at = (TIME_ZONES.binary_search(&zone).ok()).filter(|_| zone != "UTC")?;
        Some(Self {
            call,
            zone: TIME_ZONES.get(at)?,
            fits: false,
            again: false,
        })
    }

    /// A further read of this conversion.
    #[must_use]
    pub fn read_again(self) -> Self {
        let call = match self.call {
            ZoneCall::Raise => ZoneCall::Earlier,
            call => call,
        };
        Self {
            call,
            again: true,
            ..self
        }
    }

    /// How often the SQL of PostgreSQL and of MySQL reads the operand.
    #[must_use]
    pub fn reads(self) -> usize {
        match self.call {
            ZoneCall::Local => 1,
            ZoneCall::Earlier => 13,
            ZoneCall::Later => 7,
            ZoneCall::Raise => 25,
        }
    }

    /// Whether the SQL can fail for some row.
    #[must_use]
    pub fn fails(self) -> bool {
        !self.again && (!self.fits || self.call == ZoneCall::Raise)
    }
}

/// Whether a written time is two days or more within the range of each type and within what MySQL
/// converts, so that its conversion needs no guard: a server then reads it as the constant it is.
#[must_use]
pub fn far_inside(time: &DateTime) -> bool {
    // From 1970-01-03 to 2037-12-28.
    (30_610_396_800_000_000..32_755_881_600_000_000).contains(&after_first(time))
}

/// The names that PostgreSQL reads as an abbreviation with one offset for all times, `CET` as one
/// hour without a summer time, or, like `EST5EDT`, as today's US rules for all years where the server
/// has no file of the zone; and the zone that has the times of each, from 1970 on.
pub const POSTGRES_ZONES: &[(&str, &str)] = &[
    ("CET", "Europe/Brussels"),
    ("CST6CDT", "America/Chicago"),
    ("EET", "Europe/Athens"),
    ("EST", "America/Panama"),
    ("EST5EDT", "America/New_York"),
    ("HST", "Pacific/Honolulu"),
    ("MET", "Europe/Brussels"),
    ("MST", "America/Phoenix"),
    ("MST7MDT", "America/Denver"),
    ("PST8PDT", "America/Los_Angeles"),
    ("WET", "Europe/Lisbon"),
];

/// The name of a listed zone as PostgreSQL's SQL writes it.
#[must_use]
pub fn postgres_zone(zone: &str) -> &str {
    let found = POSTGRES_ZONES.iter().find(|(name, _)| *name == zone);
    found.map_or(zone, |(_, zone)| zone)
}

/// The failure of a time outside the range of what a conversion gives.
fn out_of_range(call: ZoneCall) -> &'static str {
    match call {
        ZoneCall::Local => TIMESTAMP_OUT_OF_RANGE,
        _ => INSTANT_OUT_OF_RANGE,
    }
}

/// What each candidate gives, by the offset of a day before and of a day after, whether the zone
/// shows the operand at it, and whether the two offsets differ.
struct Probes {
    values: [String; 2],
    shown: [String; 2],
    hidden: [String; 2],
    differ: String,
}

impl Probes {
    /// That of the day before where the zone shows the time at it, and where it skips the time.
    fn earlier(&self) -> String {
        let ([before, after], [first, _], [_, second]) = (&self.values, &self.shown, &self.hidden);
        format!("CASE WHEN {first} OR {second} THEN {before} ELSE {after} END")
    }

    /// That of the one instant, else one of two failures. A NULL passes each test and stays
    /// NULL.
    fn raising(&self, missing: &str, duplicate: &str) -> String {
        let ([before, after], [first, second]) = (&self.values, &self.shown);
        let (hidden, differ) = (&self.hidden[0], &self.differ);
        format!(
            "CASE WHEN {first} THEN CASE WHEN {differ} AND {second} THEN {duplicate} ELSE {before} END WHEN {second} THEN {after} WHEN {hidden} THEN {missing} END"
        )
    }
}

/// PostgreSQL reads the value once here: LEAST and GREATEST move one outside the civil range, an
/// infinite one too, to a time beside it, NULLIF makes it NULL, and COALESCE puts the failing cast
/// in its place. The noon of PostgreSQL's first day stands for NULL, which LEAST would skip, since
/// a column can hold -infinity, and then infinity does. The second `|| ''` is the eleventh operator of
/// a `local`: PostgreSQL computes a value that costs over ten after the sort of a LIMIT, so that no
/// row which the LIMIT leaves out can fail (`expressions::_render_call`).
fn postgres_kept(value: &str, failure: &str) -> String {
    let (above, below) = (
        "TIMESTAMP '9999-12-31 23:59:59.5'",
        "TIMESTAMP '0999-12-31 23:59:59.999999'",
    );
    const NOON: &str = "TIMESTAMP '4714-11-24 12:00:00 BC'";
    format!(
        "NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(COALESCE(NULLIF(LEAST(COALESCE({value}, {NOON}), {above}), {NOON}), TIMESTAMP 'infinity'), {below}), {below}), {above}), CAST((SELECT '{failure}') || '' || '' AS timestamp)), TIMESTAMP 'infinity')"
    )
}

pub(crate) fn postgres(asked: Zoned) -> String {
    let zone = postgres_zone(asked.zone);
    let kept = |value: &str| match asked.again || asked.fits {
        true => format!("({value})"),
        false => postgres_kept(value, out_of_range(asked.call)),
    };
    if asked.call == ZoneCall::Local {
        return kept(&format!("<0> AT TIME ZONE '{zone}'"));
    }
    // The operand and the candidates are the timestamps of UTC.
    let shown = |utc: &str| format!("{utc} AT TIME ZONE 'UTC' AT TIME ZONE '{zone}'");
    let day = |sign: &str| format!("(<0> {sign} INTERVAL '1 day')");
    let offsets = ["-", "+"].map(|sign| format!("({} - {})", day(sign), shown(&day(sign))));
    let candidates = (offsets.each_ref()).map(|offset| format!("(<0> + {offset})"));
    let added = if asked.call == ZoneCall::Later {
        let after = &candidates[1];
        format!("({after} - {})", shown(after))
    } else {
        let test =
            |sign: &str| (candidates.each_ref()).map(|utc| format!("{} {sign} <0>", shown(utc)));
        let probes = Probes {
            shown: test("="),
            hidden: test("<>"),
            differ: offsets.join(" <> "),
            values: offsets,
        };
        if asked.call == ZoneCall::Raise {
            let raise = |text| format!("CAST((SELECT '{text}') || '' AS interval)");
            probes.raising(&raise(LOCAL_TIME_MISSING), &raise(LOCAL_TIME_DUPLICATE))
        } else {
            probes.earlier()
        }
    };
    // No server subtracts an infinite time from itself, so the first read finds one.
    let first = if asked.again || asked.fits {
        "<0>".to_owned()
    } else {
        kept("<0>")
    };
    format!(
        "({} AT TIME ZONE 'UTC')",
        kept(&format!("{first} + {added}"))
    )
}

/// What MySQL converts, from the first time to the last, whose difference in microseconds is
/// 9223372036854775807 less the number that begins the sum of the guard. CONVERT_TZ() returns an
/// earlier time as it is, and has no summer time after 2037. The probes of an `instant` are a day
/// from its time.
const MYSQL_LOCAL: (&str, i128, &str) = (
    "TIMESTAMP '1970-01-01 00:00:01.000000'",
    2_145_916_798_999_999,
    MYSQL_ZONED_LOCAL_RAISE,
);
const MYSQL_INSTANT: (&str, i128, &str) = (
    "TIMESTAMP '1970-01-02 00:00:01.000000'",
    2_145_743_998_999_999,
    MYSQL_ZONED_INSTANT_RAISE,
);

pub(crate) fn mysql(asked: Zoned) -> String {
    let zone = asked.zone;
    let shown = |utc: &str| format!("CONVERT_TZ({utc}, '+00:00', '{zone}')");
    // 0 for a zone that the server has rules for. CONVERT_TZ() gives NULL for any other.
    let known = format!(
        "COALESCE(MICROSECOND({}), {})",
        shown("TIMESTAMP '2000-01-01 00:00:00.000000'"),
        mysql_raise(MYSQL_TIME_ZONE_MISSING)
    );
    // The operand within the window of CONVERT_TZ(), which `inside` reads once.
    let inside = |(start, most, raise): (&str, i128, &str), more: &str| {
        format!(
            "DATE_ADD({start}, INTERVAL 9223372036854775807 - ({raise} + ({most} - ({raise} + TIMESTAMPDIFF(MICROSECOND, {start}, <0>) - {raise}))){more} MICROSECOND)"
        )
    };
    if asked.call == ZoneCall::Local {
        if asked.again {
            return shown("<0>");
        }
        // CONVERT_TZ() looks for its zones before it reads its time, so the zone holds the test.
        let time = if asked.fits {
            "<0>".to_owned()
        } else {
            inside(MYSQL_LOCAL, "")
        };
        return format!("CONVERT_TZ({time}, '+00:00', IF({known} = 0, '{zone}', NULL))");
    }
    let day = |function: &str| format!("{function}(<0>, INTERVAL 1 DAY)");
    let offset = |utc: &str| format!("TIMESTAMPDIFF(MICROSECOND, {}, {utc})", shown(utc));
    let offsets = ["DATE_SUB", "DATE_ADD"].map(|function| offset(&day(function)));
    let candidates =
        (offsets.each_ref()).map(|offset| format!("DATE_ADD(<0>, INTERVAL {offset} MICROSECOND)"));
    let added = if asked.call == ZoneCall::Later {
        offset(&candidates[1])
    } else {
        let test =
            |sign: &str| (candidates.each_ref()).map(|utc| format!("{} {sign} <0>", shown(utc)));
        let probes = Probes {
            shown: test("="),
            hidden: test("<>"),
            differ: offsets.join(" <> "),
            values: offsets,
        };
        if asked.call == ZoneCall::Raise {
            let raise = |number| mysql_raise(number);
            probes.raising(
                &raise(MYSQL_LOCAL_TIME_MISSING),
                &raise(MYSQL_LOCAL_TIME_DUPLICATE),
            )
        } else {
            probes.earlier()
        }
    };
    let first = match (asked.again, asked.fits) {
        (true, _) => "<0>".to_owned(),
        (false, true) => format!("DATE_ADD(<0>, INTERVAL {known} MICROSECOND)"),
        (false, false) => inside(MYSQL_INSTANT, &format!(" + {known}")),
    };
    // The operand stands first, so that MySQL sees that the value is NULL where the operand is.
    format!("DATE_ADD({first}, INTERVAL {added} MICROSECOND)")
}

/// The text of DuckDB, whose times are microseconds since 1970 here, without another `<` than that
/// of a read. DuckDB computes an expression once that the text holds twice. It knows no range of what
/// `timezone()` gives for a column, so it drops no test of one, as `Guard::Nested` of `pietto_emit` hides
/// others. `pietto_emit` puts one more test around the `instant` of a time that DuckDB knows.
#[must_use]
pub fn duckdb(asked: Zoned) -> String {
    let zone = asked.zone;
    let error = |text: &str| format!("error('{text}')");
    let guarded = !asked.again && !asked.fits;
    let failure = error(out_of_range(asked.call));
    if asked.call == ZoneCall::Local {
        let value = format!("timezone('{zone}', <0>)");
        if !guarded {
            return value;
        }
        return format!(
            "CASE WHEN {value} NOT BETWEEN TIMESTAMP '1000-01-01 00:00:00' AND TIMESTAMP '9999-12-31 23:59:59.499999' THEN {failure} ELSE {value} END"
        );
    }
    let shown = |utc: &str| format!("epoch_us(timezone('{zone}', make_timestamptz({utc})))");
    let day = |sign: &str| shown(&format!("epoch_us(<0>) {sign} 86400000000"));
    let candidates =
        ["-", "+"].map(|sign| format!("(2 * epoch_us(<0>) {sign} 86400000000 - {})", day(sign)));
    let test = |sign: &str| {
        (candidates.each_ref()).map(|utc| format!("{} {sign} epoch_us(<0>)", shown(utc)))
    };
    // The guard stands in each branch: around the CASE it would write the value twice.
    let values = (candidates.each_ref()).map(|utc| {
        let value = format!("make_timestamptz({utc})");
        if !guarded {
            return value;
        }
        format!(
            "CASE WHEN {utc} NOT BETWEEN -30610224000000000 AND 253402300799499999 THEN {failure} ELSE {value} END"
        )
    });
    let probes = Probes {
        shown: test("="),
        hidden: test("!="),
        differ: format!("{} - {} != 172800000000", day("+"), day("-")),
        values,
    };
    match asked.call {
        ZoneCall::Raise => probes.raising(&error(LOCAL_TIME_MISSING), &error(LOCAL_TIME_DUPLICATE)),
        ZoneCall::Later => {
            let ([before, after], [_, second]) = (&probes.values, &probes.shown);
            format!("CASE WHEN {second} THEN {after} ELSE {before} END")
        }
        _ => probes.earlier(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALLS: [ZoneCall; 4] = [
        ZoneCall::Local,
        ZoneCall::Earlier,
        ZoneCall::Later,
        ZoneCall::Raise,
    ];
    const WRITERS: [fn(Zoned) -> String; 3] = [postgres, mysql, duckdb];

    fn asked(call: ZoneCall) -> Zoned {
        Zoned {
            call,
            zone: "Europe/Paris",
            fits: false,
            again: false,
        }
    }

    fn reads(sql: &str) -> usize {
        sql.matches("<0>").count()
    }

    #[test]
    fn a_form_reads_its_operand_so_many_times() {
        for call in CALLS {
            for fits in [false, true] {
                for asked in [
                    Zoned {
                        fits,
                        ..asked(call)
                    },
                    asked(call).read_again(),
                ] {
                    assert_eq!(reads(&postgres(asked)), asked.reads(), "{asked:?}");
                    assert_eq!(reads(&mysql(asked)), asked.reads(), "{asked:?}");
                }
            }
        }
        let duck = |again: bool| {
            CALLS.map(|call| {
                let asked = asked(call);
                reads(&duckdb(if again { asked.read_again() } else { asked }))
            })
        };
        assert_eq!(duck(false), [2, 14, 11, 22]);
        assert_eq!(duck(true), [1, 10, 7, 10]);
    }

    #[test]
    fn the_calls_and_policies_of_check_have_a_form() {
        let asked = |callee, zone, policy| Zoned::new(callee, zone, policy).map(|asked| asked.call);
        let paris = "Europe/Paris";
        assert_eq!(asked("local", paris, None), Some(ZoneCall::Local));
        assert_eq!(asked("instant", paris, None), Some(ZoneCall::Earlier));
        let policies = pietto_semantic::semantic::times::POLICIES;
        assert_eq!(
            [0, 1, 2].map(|at| asked("instant", paris, Some(policies[at]))),
            [ZoneCall::Earlier, ZoneCall::Later, ZoneCall::Raise].map(Some)
        );
        assert_eq!(asked("instant", "europe/paris", None), None);
        assert_eq!(asked("instant", "UTC", None), None);
        assert_eq!(asked("instant", paris, Some("later' --")), None);
    }

    #[test]
    fn postgres_has_no_zone_of_one_offset_for_another() {
        let cet = Zoned {
            zone: "CET",
            ..asked(ZoneCall::Local)
        };
        assert!(postgres(cet).contains("'Europe/Brussels'"));
        assert!(mysql(cet).contains("'CET'") && duckdb(cet).contains("'CET'"));
        assert_eq!(postgres_zone("Etc/GMT-5"), "Etc/GMT-5");
    }

    #[test]
    fn each_failure_stands_in_the_forms_that_can_have_it() {
        for call in CALLS {
            let whole = asked(call);
            let fits = Zoned {
                fits: true,
                ..whole
            };
            for write in WRITERS {
                let sql = write(whole);
                assert_eq!(sql.matches('(').count(), sql.matches(')').count(), "{sql}");
                let again = write(whole.read_again());
                assert!(!again.contains("Pietto") && !again.contains("9223372036854775807"));
            }
            for write in [postgres, duckdb] {
                assert!(write(whole).contains(out_of_range(call)));
                assert!(!write(fits).contains(out_of_range(call)));
                for failure in [LOCAL_TIME_MISSING, LOCAL_TIME_DUPLICATE] {
                    let raises = call == ZoneCall::Raise;
                    assert_eq!(write(whole).contains(failure), raises);
                    assert_eq!(write(fits).contains(failure), raises);
                }
            }
            let window = match call {
                ZoneCall::Local => MYSQL_ZONED_LOCAL_RAISE,
                _ => MYSQL_ZONED_INSTANT_RAISE,
            };
            assert_eq!(mysql(whole).matches(window).count(), 3);
            assert!(!mysql(fits).contains(window));
            for asked in [whole, fits] {
                let missing = mysql_raise(MYSQL_TIME_ZONE_MISSING);
                assert_eq!(mysql(asked).matches(&missing).count(), 1);
            }
        }
    }

    #[test]
    fn the_window_of_a_guard_is_the_number_that_begins_it() {
        for (_, most, raise) in [MYSQL_LOCAL, MYSQL_INSTANT] {
            assert_eq!(raise.parse::<i128>(), Ok(i128::from(i64::MAX) - most));
        }
    }

    #[test]
    fn a_written_time_two_days_inside_needs_no_guard() {
        use pietto_ast::ast_nodes::LiteralValue;
        use pietto_semantic::semantic::constants::_temporal;
        let inside = |text| {
            matches!(_temporal("Timestamp", text),
                Some(LiteralValue::DateTime(time)) if far_inside(&time))
        };
        for (text, fits) in [
            ("1970-01-02 23:59:59.999999", false),
            ("1970-01-03 00:00:00", true),
            ("2037-12-28 23:59:59.999999", true),
            ("2037-12-29 00:00:00", false),
            ("1000-01-01 00:00:00", false),
            ("9999-12-31 23:59:59.499999", false),
        ] {
            assert_eq!(inside(text), fits, "{text}");
        }
    }

    /// `cargo test -p pietto-sql print_the_forms -- --ignored --nocapture`, for the campaigns.
    #[test]
    #[ignore = "prints the forms"]
    fn print_the_forms() {
        let writers = ["Postgres", "MySql", "DuckDb"].into_iter().zip(WRITERS);
        for (target, write) in writers {
            for call in CALLS {
                let whole = asked(call);
                let fits = Zoned {
                    fits: true,
                    ..whole
                };
                for (reads, asked) in [
                    ("true", whole),
                    ("false", whole.read_again()),
                    ("fits", fits),
                ] {
                    let sql = write(asked).replace("Europe/Paris", "ZONE");
                    println!("FORM\t{target}\t{call:?}\t{reads}\t{sql}");
                }
            }
        }
    }
}
