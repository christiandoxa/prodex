#[test]
fn all_quota_watch_refresh_keeps_single_background_refresh_in_flight() {
    let mut refresh = AllQuotaWatchRefresh::new();
    let (release_sender, release_receiver) = mpsc::channel();
    let fallback = AllQuotaWatchSnapshot::Error {
        updated: "fallback".to_string(),
        message: "quota refresh failed unexpectedly".to_string(),
    };
    assert!(refresh.try_start(
        QUOTA_REFRESH_WORKER,
        move || {
            release_receiver
                .recv()
                .expect("test refresh should be released");
            AllQuotaWatchSnapshot::Empty {
                updated: "done".to_string(),
            }
        },
        fallback.clone(),
    ));
    assert!(!refresh.try_start(
        QUOTA_REFRESH_WORKER,
        || panic!("second refresh started"),
        fallback,
    ));
    assert!(refresh.take().is_none());

    release_sender
        .send(())
        .expect("test refresh release should send");
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut completed = None;
    while Instant::now() < deadline {
        if let Some(snapshot) = refresh.take() {
            completed = Some(snapshot);
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }

    assert!(matches!(
        completed,
        Some(AllQuotaWatchSnapshot::Empty { updated }) if updated == "done"
    ));
}
