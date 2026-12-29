use alchemy_domain_test::Timestamp;

#[test]
#[ignore = "known bug reproducer: serde Timestamp accepts invalid calendar date"]
fn bug_serde_timestamp_accepts_invalid_calendar_date() {
    let parsed = serde_json::from_str::<Timestamp>("\"2026-02-29T00:00:00Z\"");
    assert!(parsed.is_err(), "serde must reject 2026-02-29, got {parsed:?}");
}

// ----------------------------------------------------------------------------
