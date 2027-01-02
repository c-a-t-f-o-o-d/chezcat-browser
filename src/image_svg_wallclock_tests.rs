use super::*;

/// 2000-01-01T00:00:00Z.
const MILLENNIUM: f64 = 946_684_800_000.;

/// Seconds after a begin for a user whose clock is two hours ahead of UTC.
fn after(text: &str, begin: f64) -> Option<f64> {
    WallTime::read(text)?.seconds(begin, &|utc| Ok(utc + 120. * MINUTE), &|local| Ok(local - 120. * MINUTE))
}

#[test]
fn the_examples_of_the_standard_name_their_times() {
    for text in [" 2000-01-01T00:00Z ", "2000-01-01T00:00:00Z", "2000-01-01T00:00:00.0Z", "2000-01-01T00:00:00.0-00:00", "2000-01-01T02:00", "2000-01-01T05:30+05:30"] {
        assert_eq!(after(text, MILLENNIUM), Some(0.), "{text}");
    }
    assert_eq!(after("1990-07-28T15:30-08:00", 649_207_800_000.), Some(0.));
    assert_eq!(after("1997-07-16T19:20:30.45+01:00", 869_077_230_000.), Some(0.45));
    // A date alone is its midnight, and a time alone is on the day of the begin.
    assert_eq!(after("2000-01-02", MILLENNIUM), Some(22. * 3600.));
    assert_eq!(after("08:00", MILLENNIUM), Some(6. * 3600.));
    assert_eq!(after("01:59:59.5", MILLENNIUM), Some(-0.5));
    // Here the user has the next day already.
    assert_eq!(after("08:00", MILLENNIUM - 3_600_000.), Some(7. * 3600.));
    assert_eq!(after("08:00Z", MILLENNIUM), Some(8. * 3600.));
}

#[test]
fn days_follow_the_calendar() {
    for (text, day) in [("1970-01-01", 0.), ("1969-12-31", -1.), ("2000-02-29", 11_016.), ("2000-03-01", 11_017.), ("2100-03-01", 47_541.), ("0000-03-01", -719_468.), ("9999-12-31", 2_932_896.)] {
        assert_eq!(date(text), Some(day), "{text}");
    }
}

#[test]
fn other_texts_are_no_time() {
    for text in ["", "now", "2000", "2000-1-01", "2000-13-01", "2000-00-10", "2001-02-29", "1900-02-29", "2000-01-00", "+200-01-01", "2000-01-01T", "2000-01-01 00:00", "2000-01-01t00:00",
        "24:00", "12:60", "1:30", "12:30:60", "12:30:5", "12:30:05.", "12:30:05.x", "12:30z", "12:30ZZ", "12:30+1", "12:30+01", "12:30+24:00", "12:30-", "T12:30", "12:30é"] {
        assert_eq!(WallTime::read(text), None, "{text}");
    }
}
