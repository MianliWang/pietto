//! The server releases that an emission contract names, written once: a move of one of them
//! changes its line in the first `pinned` and the image in `tests/phase66_target_pins.json`.

#[cfg(not(feature = "forge-release"))]
mod pinned {
    /// PostgreSQL's release.
    #[macro_export]
    macro_rules! postgres_release {
        () => {
            "18.7"
        };
    }
    /// MySQL's release.
    #[macro_export]
    macro_rules! mysql_release {
        () => {
            "8.4.13"
        };
    }
}

/// Rust tests keep 0.2.3's releases: its recorded fixtures name them, many only through a
/// SHA-256 over content that holds the release, and 0.2.3 cannot write them for another one.
/// `scripts/crate_graph.py` refuses this feature in the wheel.
#[cfg(feature = "forge-release")]
mod pinned {
    /// PostgreSQL's release of 0.2.3.
    #[macro_export]
    macro_rules! postgres_release {
        () => {
            "18.6"
        };
    }
    /// MySQL's release of 0.2.3.
    #[macro_export]
    macro_rules! mysql_release {
        () => {
            "8.4.12"
        };
    }
}

/// PostgreSQL's release as libpq's `server_version` states it: 18.7 is 180007.
pub const POSTGRES_VERSION_NUM: i64 = {
    let text = crate::postgres_release!().as_bytes();
    let (mut major, mut part, mut at) = (0, 0, 0);
    while at < text.len() {
        if text[at] == b'.' {
            major = part;
            part = 0;
        } else {
            part = part * 10 + (text[at] - b'0') as i64;
        }
        at += 1;
    }
    major * 10_000 + part
};

#[cfg(test)]
mod tests {
    #[test]
    fn the_number_is_the_release_of_the_text() {
        assert_eq!(crate::postgres_release!(), "18.6");
        assert_eq!(super::POSTGRES_VERSION_NUM, 180_006);
    }
}
