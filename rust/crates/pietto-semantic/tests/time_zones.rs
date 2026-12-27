//! The generated time zone names (`scripts/gen_time_zones.py`).

use pietto_semantic::generated::time_zones::{TIME_ZONES, TZDATA_VERSION};

#[test]
fn the_time_zone_names_are_sorted_and_unique() {
    assert!(TIME_ZONES.is_sorted_by(|a, b| a < b));
}

#[test]
fn a_time_zone_name_is_listed_as_iana_spells_it() {
    for name in [
        "UTC",
        "America/New_York",
        "Asia/Calcutta",
        "Etc/GMT-5",
        "Factory",
    ] {
        assert!(TIME_ZONES.binary_search(&name).is_ok(), "{name}");
    }
    for name in [
        "",
        "utc",
        "america/new_york",
        "+05:30",
        "localtime",
        "Nowhere/Nowhere",
    ] {
        assert!(TIME_ZONES.binary_search(&name).is_err(), "{name}");
    }
}

#[test]
fn the_time_zone_list_names_its_iana_release() {
    let (year, letter) = TZDATA_VERSION.split_at(4);
    assert!(year.bytes().all(|b| b.is_ascii_digit()), "{TZDATA_VERSION}");
    assert!(
        letter.len() == 1 && letter.bytes().all(|b| b.is_ascii_lowercase()),
        "{TZDATA_VERSION}"
    );
}
