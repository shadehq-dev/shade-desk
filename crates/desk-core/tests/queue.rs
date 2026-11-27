use desk_core::queue::{check_days, check_id, ran_again, report};

#[test]
fn shades_report_is_read() {
    let read = report(
        r#"{"since":"2026-11-20T10:00:00.000Z","queues":[{"queue":"mail","waiting":1,"inFlight":2,"failed":3,"finished":4}],"failed":[{"id":"7dd5a769-d216-497e-b49c-9e7163c0dd65","queue":"mail","attempts":5,"error":null,"failedAt":"2026-11-27T10:00:00.000Z","runAgain":false}]}"#,
    )
    .unwrap();
    assert_eq!((read.queues[0].in_flight, read.queues[0].finished), (2, 4));
    assert_eq!((read.failed[0].attempts, read.failed[0].error.as_deref()), (5, None));
    assert!(report("usage: queue").is_err());
}

#[test]
fn running_again_says_why_not() {
    assert!(ran_again(r#"{"ok":true,"id":"x"}"#).is_ok());
    let refused = ran_again(r#"{"ok":false,"message":"Its event is no longer kept"}"#).unwrap_err();
    assert_eq!(refused.0, "Its event is no longer kept");
    assert!(ran_again("").is_err());
}

#[test]
fn days_and_ids_are_what_shade_takes() {
    for days in [1, 7, 30] {
        assert!(check_days(days).is_ok(), "{days}");
    }
    for days in [0, 31] {
        assert!(check_days(days).is_err(), "{days}");
    }
    assert!(check_id("7dd5a769-d216-497e-b49c-9e7163c0dd65").is_ok());
    for bad in ["", "--days", "../x", "a b", &"a".repeat(65)] {
        assert!(check_id(bad).is_err(), "{bad}");
    }
}
