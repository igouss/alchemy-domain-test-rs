use alchemy_domain_test::query::PageOptions;
use alchemy_domain_test::{Redacted, Timestamp};

#[test]
fn serde_roundtrips_for_core_types() {
    use alchemy_domain_test::query::Page;
    for ts in [
        Timestamp::from_millis(0),
        Timestamp::from_millis(-1),
        Timestamp::from_millis(1_700_000_000_123),
    ] {
        let j = serde_json::to_string(&ts).unwrap();
        let back: Timestamp = serde_json::from_str(&j).unwrap();
        assert_eq!(back, ts);
    }
    let r = Redacted::new("secret".to_string());
    let j = serde_json::to_string(&r).unwrap();
    let back: Redacted<String> = serde_json::from_str(&j).unwrap();
    assert_eq!(back, r);

    let p = Page { entries: vec![1, 2, 3], cursor: Some("cur".into()) };
    let j = serde_json::to_string(&p).unwrap();
    let back: Page<i32> = serde_json::from_str(&j).unwrap();
    assert_eq!(back, p);

    let po = PageOptions::new().take(25).after("abc");
    let j = serde_json::to_string(&po).unwrap();
    let back: PageOptions = serde_json::from_str(&j).unwrap();
    assert_eq!(back, po);

    // Malformed strings rejected cleanly (invalid calendar date moved to breaker_failures.rs)
    assert!(serde_json::from_str::<Timestamp>("\"🎉\"").is_err());
}

#[test]
fn timestamp_serde_integer_paths_and_overflow() {
    assert_eq!(serde_json::from_str::<Timestamp>("0").unwrap(), Timestamp::from_millis(0));
    assert_eq!(serde_json::from_str::<Timestamp>("-123").unwrap(), Timestamp::from_millis(-123));
    assert_eq!(
        serde_json::from_str::<Timestamp>("1700000000000").unwrap(),
        Timestamp::from_millis(1_700_000_000_000)
    );
    assert!(serde_json::from_str::<Timestamp>(&u64::MAX.to_string()).is_err());
    assert!(serde_json::from_str::<Timestamp>("true").is_err());
    let msg = serde_json::from_str::<Timestamp>("true").unwrap_err().to_string();
    assert!(
        msg.contains("an RFC 3339 timestamp string or epoch milliseconds"),
        "unexpected expecting message: {msg}"
    );
}
