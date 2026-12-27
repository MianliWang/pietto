//! What the verifier expects of a `local` or an `instant` in a named zone on PostgreSQL and MySQL:
//! the SQL of `pietto_sql::sql::time_zones`, written again.

use pietto_semantic::generated::time_zones::TIME_ZONES;
use pietto_semantic::semantic::constants::_temporal;
use pietto_sql::sql::failures::{
    INSTANT_OUT_OF_RANGE, LOCAL_TIME_DUPLICATE, LOCAL_TIME_MISSING, MYSQL_LOCAL_TIME_DUPLICATE,
    MYSQL_LOCAL_TIME_MISSING, MYSQL_TIME_ZONE_MISSING, MYSQL_ZONED_INSTANT_RAISE,
    MYSQL_ZONED_LOCAL_RAISE, TIMESTAMP_OUT_OF_RANGE, mysql_raise,
};

use super::fractions::mark;
use super::*;
use crate::_project::project_scalar_meaning::civil_ticks;
use crate::_project::project_sql_emission_rows::{SQLOperation, StaticValue};

/// The microseconds since 1970 of 1970-01-03 and of 2037-12-29, between which a written time needs
/// no guard.
const NEAR: std::ops::Range<i64> = 172_800_000_000..2_145_657_600_000_000;

/// The conversion that a call of the two asks for.
struct Asked<'a> {
    zone: &'a str,
    local: bool,
    policy: &'a str,
    /// The operand is a written time in `NEAR`.
    near: bool,
}

fn text(value: &StaticValue) -> Option<&str> {
    match value {
        Some((_, PyValue::Str(text))) => text.as_str(),
        _ => None,
    }
}

/// The SQL of the conversion over `mark(0)`, or None for a zone or a policy that `check` refuses.
/// `again`: a further read of the value, whose failures the first one finds. `bare` is that of
/// `durations::mysql_written`.
pub(super) fn written(
    ast: &Ast,
    family: &str,
    value: &SQLOperation,
    again: bool,
    bare: bool,
) -> Option<String> {
    let statics: Vec<_> = (value.operands.iter())
        .map(|operand| rows::_static_literal_value(ast, operand))
        .collect();
    let zone = text(statics.get(1)?)?;
    let local = value.original.callee_name() == Some("local");
    let policy = match statics.get(2) {
        None => "earlier",
        Some(policy) => text(policy)?,
    };
    if zone == "UTC" {
        return Some(match family {
            "postgres" => format!("({} AT TIME ZONE 'UTC')", mark(0)),
            _ => mark(0),
        });
    }
    if !TIME_ZONES.contains(&zone) || local && statics.len() != 2 {
        return None;
    }
    let time = match rows::written_literal_value(ast, value.operands.first()?) {
        Some((_, PyValue::Str(text))) => _temporal("Timestamp", text.as_str()?),
        Some((_, PyValue::Datetime(time))) => _temporal("Timestamp", &time.isoformat_micro()),
        _ => None,
    };
    let near = time.is_some_and(|time| {
        matches!(PyValue::from(&time), PyValue::Datetime(time) if NEAR.contains(&civil_ticks(&time)))
    });
    let asked = Asked {
        zone,
        local,
        policy,
        near: near && !local,
    };
    match family {
        "postgres" => postgres(&asked, again),
        _ if bare => Some(mark(0)),
        _ => mysql(&asked, again),
    }
}

/// The value by the policy: `first` and `second` are what the offsets of a day before and of a day
/// after give, `at` the instants of the two, `shows` a test whether the zone shows the time at one.
fn picked(
    policy: &str,
    [first, second]: &[String; 2],
    shows: &dyn Fn(usize, &str) -> String,
    [missing, duplicate]: [&str; 2],
) -> Option<String> {
    let ([before, after], hidden) = ([0, 1].map(|at| shows(at, "=")), |at| shows(at, "<>"));
    Some(match policy {
        "earlier" => {
            format!(
                "CASE WHEN {before} OR {} THEN {first} ELSE {second} END",
                hidden(1)
            )
        }
        "raise" => format!(
            "CASE WHEN {before} THEN CASE WHEN {first} <> {second} AND {after} THEN {duplicate} \
             ELSE {first} END WHEN {after} THEN {second} WHEN {} THEN {missing} END",
            hidden(0)
        ),
        _ => return None,
    })
}

fn postgres(asked: &Asked<'_>, again: bool) -> Option<String> {
    // The zone of a name that PostgreSQL reads as an offset without a summer time, or as a rule of
    // its own where the server lacks the zone.
    let zone = match asked.zone {
        "CET" | "MET" => "Europe/Brussels",
        "EET" => "Europe/Athens",
        "WET" => "Europe/Lisbon",
        "EST" => "America/Panama",
        "MST" => "America/Phoenix",
        "HST" => "Pacific/Honolulu",
        "EST5EDT" => "America/New_York",
        "CST6CDT" => "America/Chicago",
        "MST7MDT" => "America/Denver",
        "PST8PDT" => "America/Los_Angeles",
        zone => zone,
    };
    let failure = if asked.local {
        TIMESTAMP_OUT_OF_RANGE
    } else {
        INSTANT_OUT_OF_RANGE
    };
    let within = |value: String| {
        if again || asked.near {
            return format!("({value})");
        }
        let (none, end) = ("TIMESTAMP '4714-11-24 12:00:00 BC'", "TIMESTAMP 'infinity'");
        let (low, high) = (
            "TIMESTAMP '0999-12-31 23:59:59.999999'",
            "TIMESTAMP '9999-12-31 23:59:59.5'",
        );
        let moved = format!(
            "GREATEST(COALESCE(NULLIF(LEAST(COALESCE({value}, {none}), {high}), {none}), {end}), {low})"
        );
        format!(
            "NULLIF(COALESCE(NULLIF(NULLIF({moved}, {low}), {high}), CAST((SELECT '{failure}') || '' || '' AS timestamp)), {end})"
        )
    };
    let x = mark(0);
    if asked.local {
        return Some(within(format!("{x} AT TIME ZONE '{zone}'")));
    }
    let civil = |utc: &str| format!("{utc} AT TIME ZONE 'UTC' AT TIME ZONE '{zone}'");
    let offsets = ['-', '+'].map(|sign| {
        let probe = format!("({x} {sign} INTERVAL '1 day')");
        format!("({probe} - {})", civil(&probe))
    });
    let at = |index: usize| format!("({x} + {})", offsets[index]);
    let shows = |index: usize, is: &str| format!("{} {is} {x}", civil(&at(index)));
    let fail = |text: &str| format!("CAST((SELECT '{text}') || '' AS interval)");
    let moved = if asked.policy == "later" {
        format!("({} - {})", at(1), civil(&at(1)))
    } else {
        let failures = [fail(LOCAL_TIME_MISSING), fail(LOCAL_TIME_DUPLICATE)];
        let policy = if again { "earlier" } else { asked.policy };
        picked(policy, &offsets, &shows, failures.each_ref().map(|f| &**f))?
    };
    let first = if again || asked.near {
        x.clone()
    } else {
        within(x.clone())
    };
    Some(format!(
        "({} AT TIME ZONE 'UTC')",
        within(format!("{first} + {moved}"))
    ))
}

fn mysql(asked: &Asked<'_>, again: bool) -> Option<String> {
    let (x, zone) = (mark(0), asked.zone);
    let civil = |utc: &str| format!("CONVERT_TZ({utc}, '+00:00', '{zone}')");
    let ruled = format!(
        "COALESCE(MICROSECOND({}), {})",
        civil("TIMESTAMP '2000-01-01 00:00:00.000000'"),
        mysql_raise(MYSQL_TIME_ZONE_MISSING)
    );
    let guarded = |from: &str, raise: &str, more: &str| {
        let most = i128::from(i64::MAX) - raise.parse::<i128>().ok()?;
        Some(format!(
            "DATE_ADD({from}, INTERVAL 9223372036854775807 - ({raise} + ({most} - ({raise} + TIMESTAMPDIFF(MICROSECOND, {from}, {x}) - {raise}))){more} MICROSECOND)"
        ))
    };
    if asked.local {
        if again {
            return Some(civil(&x));
        }
        let from = "TIMESTAMP '1970-01-01 00:00:01.000000'";
        let time = guarded(from, MYSQL_ZONED_LOCAL_RAISE, "")?;
        return Some(format!(
            "CONVERT_TZ({time}, '+00:00', IF({ruled} = 0, '{zone}', NULL))"
        ));
    }
    let back = |utc: &str| format!("TIMESTAMPDIFF(MICROSECOND, {}, {utc})", civil(utc));
    let offsets = ["DATE_SUB", "DATE_ADD"].map(|by| back(&format!("{by}({x}, INTERVAL 1 DAY)")));
    let at = |index: usize| format!("DATE_ADD({x}, INTERVAL {} MICROSECOND)", offsets[index]);
    let shows = |index: usize, is: &str| format!("{} {is} {x}", civil(&at(index)));
    let moved = if asked.policy == "later" {
        back(&at(1))
    } else {
        let failures = [MYSQL_LOCAL_TIME_MISSING, MYSQL_LOCAL_TIME_DUPLICATE].map(mysql_raise);
        let policy = if again { "earlier" } else { asked.policy };
        picked(policy, &offsets, &shows, failures.each_ref().map(|f| &**f))?
    };
    let first = if again {
        x
    } else if asked.near {
        format!("DATE_ADD({x}, INTERVAL {ruled} MICROSECOND)")
    } else {
        let from = "TIMESTAMP '1970-01-02 00:00:01.000000'";
        guarded(from, MYSQL_ZONED_INSTANT_RAISE, &format!(" + {ruled}"))?
    };
    Some(format!("DATE_ADD({first}, INTERVAL {moved} MICROSECOND)"))
}
