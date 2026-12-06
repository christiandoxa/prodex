    use super::*;
    fn test_quota_report(
        name: &str,
        result: std::result::Result<ProviderQuotaSnapshot, String>,
    ) -> QuotaReport {
        test_quota_report_with_provider(name, ProfileProvider::Openai, result)
    }

    fn test_quota_report_with_provider(
        name: &str,
        provider: ProfileProvider,
        result: std::result::Result<ProviderQuotaSnapshot, String>,
    ) -> QuotaReport {
        QuotaReport {
            name: name.to_string(),
            active: false,
            provider: match provider {
                ProfileProvider::Openai => QuotaReportProvider::OpenAi,
                ProfileProvider::Gemini { .. } => QuotaReportProvider::Gemini,
                ProfileProvider::Anthropic { .. } => QuotaReportProvider::Anthropic,
                ProfileProvider::Copilot { .. } => QuotaReportProvider::Copilot,
                ProfileProvider::Kiro { .. } => QuotaReportProvider::Kiro,
                ProfileProvider::Agy { .. } => QuotaReportProvider::Agy,
            },
            auth: AuthSummary {
                label: match provider {
                    ProfileProvider::Copilot { .. } => "copilot".to_string(),
                    ProfileProvider::Gemini { .. } => "gemini".to_string(),
                    ProfileProvider::Anthropic { .. } => "anthropic".to_string(),
                    ProfileProvider::Kiro { .. } => "kiro".to_string(),
                    ProfileProvider::Agy { .. } => "agy".to_string(),
                    _ => "chatgpt".to_string(),
                },
                quota_compatible: true,
            },
            workspace_id: None,
            workspace_name: None,
            result,
            fetched_at: 1_700_000_000,
        }
    }

    fn test_usage(email: &str) -> ProviderQuotaSnapshot {
        ProviderQuotaSnapshot::OpenAi(UsageResponse {
            email: Some(email.to_string()),
            plan_type: Some("plus".to_string()),
            rate_limit: None,
            code_review_rate_limit: None,
            rate_limit_reset_credits: None,
            additional_rate_limits: Vec::new(),
        })
    }

    fn test_openai_usage_with_windows(
        five_hour_used_percent: i64,
        weekly_used_percent: i64,
        reset_at: i64,
    ) -> UsageResponse {
        UsageResponse {
            email: Some("main@example.com".to_string()),
            plan_type: Some("plus".to_string()),
            rate_limit: Some(WindowPair {
                allowed: None,
                limit_reached: None,
                extra: std::collections::BTreeMap::new(),
                primary_window: Some(UsageWindow {
                    used_percent: Some(five_hour_used_percent),
                    reset_at: Some(reset_at),
                    limit_window_seconds: Some(5 * 60 * 60),
                }),
                secondary_window: Some(UsageWindow {
                    used_percent: Some(weekly_used_percent),
                    reset_at: Some(reset_at),
                    limit_window_seconds: Some(7 * 24 * 60 * 60),
                }),
            }),
            code_review_rate_limit: None,
            rate_limit_reset_credits: None,
            additional_rate_limits: Vec::new(),
        }
    }

    fn test_openai_quota_report(usage: UsageResponse) -> QuotaReport {
        test_quota_report("main", Ok(ProviderQuotaSnapshot::OpenAi(usage)))
    }
    fn test_gemini_quota(email: &str) -> ProviderQuotaSnapshot {
        ProviderQuotaSnapshot::Gemini(GeminiQuotaInfo {
            email: Some(email.to_string()),
            plan: Some("pro".to_string()),
            project_id: Some("test-project".to_string()),
            buckets: Vec::new(),
        })
    }

    #[test]
    fn quota_watch_footer_shows_one_scroll_notice() {
        let reports = (0..4)
            .map(|index| test_quota_report(&format!("profile-{index}"), Ok(test_usage("main"))))
            .collect::<Vec<_>>();
        let output = render_all_quota_watch_report_output_with_layout(
            &reports,
            AllQuotaWatchLayout {
                detail: false,
                scroll_offset: 1,
                sort: QuotaReportSort::Profile,
                provider_filter: QuotaProviderFilter::All,
                provider_filter_locked: false,
                total_width: 100,
                max_lines: None,
            },
        );

        assert_eq!(output.matches("1 above, 0 below").count(), 1, "{output}");
        assert!(output.contains("filter: all | 2-4/4; 1 above, 0 below"));
    }

    #[test]
    fn quota_watch_tui_fallback_message_redacts_secret_like_error() {
        let err = anyhow::anyhow!("failed: Authorization: Bearer quota-tui-token")
            .context("quota TUI startup failed");

        let message = quota_watch_tui_fallback_message(&err);

        assert!(message.starts_with(
            "prodex quota TUI unavailable, falling back to plain watch: quota TUI startup failed"
        ));
        assert!(message.contains("quota TUI startup failed"));
        assert!(message.contains("Authorization: Bearer <redacted>"));
        assert!(!message.contains("quota-tui-token"));
    }

    #[test]
    fn quota_watch_scroll_range_uses_window_metadata() {
        let range = quota_watch_scroll_range(&RenderedQuotaReportWindow {
            output: String::new(),
            shown_profiles: 3,
            total_profiles: 12,
            start_profile: 9,
            hidden_before: 9,
            hidden_after: 0,
        });

        assert_eq!(range.as_deref(), Some("10-12/12; 9 above, 0 below"));
    }

    #[test]
    fn quota_watch_tui_footer_surfaces_profiles_hidden_by_terminal_height() {
        let reports = (0..4)
            .map(|index| test_quota_report(&format!("profile-{index}"), Ok(test_usage("main"))))
            .collect::<Vec<_>>();
        let frame = build_all_quota_watch_tui_frame(
            &AllQuotaWatchSnapshot::Reports {
                updated: "now".to_string(),
                reports,
            },
            AllQuotaWatchLayout {
                detail: false,
                scroll_offset: 0,
                sort: QuotaReportSort::Remaining,
                provider_filter: QuotaProviderFilter::All,
                provider_filter_locked: false,
                total_width: 100,
                max_lines: Some(1),
            },
        );

        assert!(frame.footer.contains("0/4 visible; 0 above, 4 below"));
    }

    #[test]
    fn quota_watch_max_scroll_offset_stops_at_last_visible_window() {
        let reports = (0..4)
            .map(|index| test_quota_report(&format!("profile-{index}"), Ok(test_usage("main"))))
            .collect::<Vec<_>>();

        let filtered_reports = filter_quota_reports_by_provider(&reports, QuotaProviderFilter::All);
        assert!(std::ptr::eq(filtered_reports.as_ref(), reports.as_slice()));
        let max_lines = render_quota_reports_window_with_sort(
            &filtered_reports,
            false,
            None,
            100,
            0,
            true,
            QuotaReportSort::Remaining,
        )
        .output
        .lines()
        .count() - 1;
        let max_scroll = prodex_quota::quota_report_max_scroll_offset(
            &filtered_reports,
            false,
            max_lines,
            100,
            QuotaReportSort::Remaining,
        );
        let window = render_quota_reports_window_with_sort(
            &filtered_reports,
            false,
            Some(max_lines),
            100,
            max_scroll,
            true,
            QuotaReportSort::Remaining,
        );

        assert_eq!(window.hidden_after, 0);
        assert!(window.hidden_before > 0);
        assert!(matches!(
            apply_quota_watch_command(QuotaWatchCommand::Down, max_scroll, max_scroll),
            QuotaWatchCommandOutcome::Continue(next) if next == max_scroll
        ));
    }

    #[test]
    fn quota_watch_update_command_forces_refresh_action() {
        assert!(matches!(
            apply_quota_watch_command(QuotaWatchCommand::Update, 0, 0),
            QuotaWatchCommandOutcome::Update
        ));
    }

    #[test]
    fn quota_watch_quit_key_accepts_ctrl_c_and_ctrl_z() {
        assert!(quota_watch_quit_key(KeyEvent::new(
            KeyCode::Char('c'),
            KeyModifiers::CONTROL,
        )));
        assert!(quota_watch_quit_key(KeyEvent::new(
            KeyCode::Char('z'),
            KeyModifiers::CONTROL,
        )));
        assert!(quota_watch_quit_key(KeyEvent::new(
            KeyCode::Esc,
            KeyModifiers::NONE,
        )));
        assert!(quota_watch_quit_key(KeyEvent::new(
            KeyCode::Char('q'),
            KeyModifiers::NONE,
        )));
        assert!(!quota_watch_quit_key(KeyEvent::new(
            KeyCode::Char('c'),
            KeyModifiers::NONE,
        )));
        assert!(!quota_watch_quit_key(KeyEvent::new(
            KeyCode::Char('z'),
            KeyModifiers::NONE,
        )));
    }

    #[test]
    fn all_quota_watch_merge_preserves_previous_successful_report_on_transient_refresh_error() {
        let previous = AllQuotaWatchSnapshot::Reports {
            updated: "before".to_string(),
            reports: vec![test_quota_report(
                "main",
                Ok(test_usage("main@example.com")),
            )],
        };
        let next = AllQuotaWatchSnapshot::Reports {
            updated: "after".to_string(),
            reports: vec![test_quota_report("main", Err("HTTP 503".to_string()))],
        };

        let merged = merge_all_quota_watch_snapshot(&previous, next);

        let AllQuotaWatchSnapshot::Reports {
            updated, reports, ..
        } = merged
        else {
            panic!("expected report snapshot");
        };
        assert_eq!(updated, "after");
        assert!(reports[0].result.is_ok());
    }

    #[test]
    fn all_quota_watch_merge_does_not_preserve_previous_success_on_auth_error() {
        let previous = AllQuotaWatchSnapshot::Reports {
            updated: "before".to_string(),
            reports: vec![test_quota_report(
                "main",
                Ok(test_usage("main@example.com")),
            )],
        };
        let next = AllQuotaWatchSnapshot::Reports {
            updated: "after".to_string(),
            reports: vec![test_quota_report(
                "main",
                Err("unauthorized: runtime saw token invalidated".to_string()),
            )],
        };

        let merged = merge_all_quota_watch_snapshot(&previous, next);

        let AllQuotaWatchSnapshot::Reports { reports, .. } = merged else {
            panic!("expected report snapshot");
        };
        assert!(reports[0]
            .result
            .as_ref()
            .unwrap_err()
            .contains("token invalidated"));
    }

    #[test]
    fn quota_watch_auth_backoff_does_not_replace_fresh_success() {
        let snapshot = AllQuotaWatchSnapshot::Reports {
            updated: "2026-06-26 10:00:00 UTC".to_string(),
            reports: vec![test_quota_report("main", Ok(test_usage("main@example.com")))],
        };

        let overlay = quota_watch_snapshot_with_auth_backoff(
            &snapshot,
            &std::collections::BTreeSet::from(["main".to_string()]),
        );

        assert!(std::ptr::eq(overlay.as_ref(), &snapshot));
    }

    #[test]
    fn quota_watch_auth_backoff_replaces_failed_refresh() {
        let snapshot = AllQuotaWatchSnapshot::Reports {
            updated: "2026-06-26 10:00:00 UTC".to_string(),
            reports: vec![test_quota_report(
                "main",
                Err("quota refresh failed".to_string()),
            )],
        };

        let overlay = quota_watch_snapshot_with_auth_backoff(
            &snapshot,
            &std::collections::BTreeSet::from(["main".to_string()]),
        );

        let AllQuotaWatchSnapshot::Reports { reports, .. } = overlay.as_ref() else {
            panic!("expected reports snapshot");
        };
        assert!(
            reports[0]
                .result
                .as_ref()
                .unwrap_err()
                .contains("prodex login main")
        );
    }

    #[test]
    fn all_quota_watch_merge_keeps_previous_snapshot_on_full_refresh_error() {
        let previous = AllQuotaWatchSnapshot::Reports {
            updated: "before".to_string(),
            reports: vec![test_quota_report(
                "main",
                Ok(test_usage("main@example.com")),
            )],
        };

        let merged = merge_all_quota_watch_snapshot(
            &previous,
            AllQuotaWatchSnapshot::Error {
                updated: "after".to_string(),
                message: "load failed".to_string(),
            },
        );

        let AllQuotaWatchSnapshot::Reports {
            updated, reports, ..
        } = merged
        else {
            panic!("expected previous report snapshot");
        };
        assert_eq!(updated, "before");
        assert!(reports[0].result.is_ok());
    }

    #[test]
    fn quota_watch_sort_command_cycles_sort_mode() {
        assert!(matches!(
            apply_quota_watch_command(QuotaWatchCommand::Sort, 3, 10),
            QuotaWatchCommandOutcome::Sort
        ));
        assert_eq!(QuotaReportSort::Current.next(), QuotaReportSort::Remaining);
        assert_eq!(QuotaReportSort::Remaining.next(), QuotaReportSort::Profile);
        assert_eq!(QuotaReportSort::Plan.next(), QuotaReportSort::Current);
    }

    #[test]
    fn all_quota_watch_current_sort_places_active_profile_first() {
        let mut reports = vec![
            test_quota_report("low-reset", Ok(test_usage("low@example.com"))),
            test_quota_report("active-late", Ok(test_usage("active@example.com"))),
        ];
        reports[1].active = true;

        let output = render_all_quota_watch_report_output(
            &reports,
            false,
            0,
            QuotaReportSort::Current,
            QuotaProviderFilter::All,
            false,
        );

        assert!(output.contains("sort: current"));
        assert!(output.contains("\n\nsort: current"));
        assert!(
            output.find("active-late").unwrap() < output.find("low-reset").unwrap(),
            "active profile should be rendered before other profiles"
        );
        assert!(output.contains("* active-late"));
    }

    #[test]
    fn quota_watch_filter_command_cycles_provider_filter() {
        assert!(matches!(
            apply_quota_watch_command(QuotaWatchCommand::Filter, 3, 10),
            QuotaWatchCommandOutcome::Filter
        ));
        assert_eq!(QuotaProviderFilter::All.next(), QuotaProviderFilter::OpenAi);
        assert_eq!(
            QuotaProviderFilter::OpenAi.next(),
            QuotaProviderFilter::Gemini
        );
        assert_eq!(
            QuotaProviderFilter::Gemini.next(),
            QuotaProviderFilter::Anthropic
        );
        assert_eq!(
            QuotaProviderFilter::Anthropic.next(),
            QuotaProviderFilter::Copilot
        );
        assert_eq!(
            QuotaProviderFilter::Copilot.next(),
            QuotaProviderFilter::Kiro
        );
        assert_eq!(
            QuotaProviderFilter::Kiro.next(),
            QuotaProviderFilter::DeepSeek
        );
        assert_eq!(
            QuotaProviderFilter::DeepSeek.next(),
            QuotaProviderFilter::Local
        );
        assert_eq!(
            QuotaProviderFilter::Local.next(),
            QuotaProviderFilter::Agy
        );
        assert_eq!(QuotaProviderFilter::Agy.next(), QuotaProviderFilter::All);
    }

    #[test]
    fn openai_locked_detail_watch_can_update_log_header_cache() {
        assert!(quota_watch_runtime_usage_cache_enabled(
            true,
            &QuotaAuthFilter::All,
            QuotaProviderFilter::OpenAi
        ));
        assert!(quota_watch_runtime_usage_cache_enabled(
            true,
            &QuotaAuthFilter::All,
            QuotaProviderFilter::All
        ));
        assert!(!quota_watch_runtime_usage_cache_enabled(
            true,
            &QuotaAuthFilter::All,
            QuotaProviderFilter::Gemini
        ));
        assert!(!quota_watch_runtime_usage_cache_enabled(
            false,
            &QuotaAuthFilter::All,
            QuotaProviderFilter::OpenAi
        ));
    }

    #[test]
    fn quota_provider_filter_parses_aliases() {
        assert_eq!(
            QuotaProviderFilter::parse("openai").unwrap(),
            QuotaProviderFilter::OpenAi
        );
        assert_eq!(
            QuotaProviderFilter::parse("google-gemini").unwrap(),
            QuotaProviderFilter::Gemini
        );
        assert_eq!(
            QuotaProviderFilter::parse("claude").unwrap(),
            QuotaProviderFilter::Anthropic
        );
        assert_eq!(
            QuotaProviderFilter::parse("github-copilot").unwrap(),
            QuotaProviderFilter::Copilot
        );
        assert_eq!(
            QuotaProviderFilter::parse("kiro").unwrap(),
            QuotaProviderFilter::Kiro
        );
        assert_eq!(
            QuotaProviderFilter::parse("deepseek").unwrap(),
            QuotaProviderFilter::DeepSeek
        );
        assert_eq!(
            QuotaProviderFilter::parse("openai-compatible").unwrap(),
            QuotaProviderFilter::Local
        );
    }

    #[test]
    fn quota_provider_filter_preserves_normalized_error_and_native_membership() {
        for (raw, expected) in [
            ("\u{2003}OPENAI_COMPATIBLE\u{00a0}", QuotaProviderFilter::Local),
            (" ANTI_GRAVITY ", QuotaProviderFilter::Agy),
            ("\u{0085}\u{3000}", QuotaProviderFilter::All),
        ] {
            assert_eq!(QuotaProviderFilter::parse(raw).unwrap(), expected);
        }
        assert_eq!(
            QuotaProviderFilter::parse(" UNKNOWN_PROVIDER ").unwrap_err().to_string(),
            "invalid quota provider filter 'unknown-provider'; supported values are all, openai, gemini, anthropic, claude, copilot, kiro, deepseek, local, agy"
        );
        let codex_home = crate::test_support::TestTempDir::new("quota-provider-filter");
        let profiles = [
            (ProfileProvider::Openai, QuotaProviderFilter::OpenAi),
            (ProfileProvider::Gemini { email: "test@example.com".to_string(), project_id: None }, QuotaProviderFilter::Gemini),
            (ProfileProvider::Anthropic { account: None, auth_method: None }, QuotaProviderFilter::Anthropic),
            (ProfileProvider::Copilot { host: "example.com".to_string(), login: "test-user".to_string(), api_url: "https://example.com".to_string(), access_type_sku: None, copilot_plan: None }, QuotaProviderFilter::Copilot),
            (ProfileProvider::Kiro { auth_key: "synthetic".to_string(), auth_kind: None, profile_arn: None, profile_name: None, start_url: None, region: None }, QuotaProviderFilter::Kiro),
            (ProfileProvider::Agy { account: None }, QuotaProviderFilter::Agy),
        ];
        for (provider, owning) in profiles {
            for filter in [QuotaProviderFilter::All, QuotaProviderFilter::OpenAi, QuotaProviderFilter::Gemini, QuotaProviderFilter::Anthropic, QuotaProviderFilter::Copilot, QuotaProviderFilter::Kiro, QuotaProviderFilter::DeepSeek, QuotaProviderFilter::Local, QuotaProviderFilter::Agy] {
                assert_eq!(
                    filter.matches_profile(&provider, codex_home.path()),
                    filter == QuotaProviderFilter::All || filter == owning
                );
            }
        }
        for (provider_id, filter) in [
            ("prodex-deepseek", QuotaProviderFilter::DeepSeek),
            ("prodex-local", QuotaProviderFilter::Local),
        ] {
            std::fs::write(
                codex_home.path().join("config.toml"),
                format!("model_provider = {provider_id:?}\n"),
            )
            .unwrap();
            assert!(
                filter.matches_profile(&ProfileProvider::Openai, codex_home.path()),
                "configured model provider {provider_id} should match its quota filter"
            );
        }
    }

    #[test]
    fn virtual_provider_filter_keeps_failed_quota_reports_visible() {
        let mut deepseek = test_quota_report("deepseek", Err("unavailable".to_string()));
        deepseek.provider = QuotaReportProvider::DeepSeek;
        let mut local = test_quota_report("local", Err("unavailable".to_string()));
        local.provider = QuotaReportProvider::Local;

        assert!(QuotaProviderFilter::DeepSeek.matches_report(&deepseek));
        assert!(QuotaProviderFilter::Local.matches_report(&local));
    }

    #[test]
    fn watch_text_renders_error_without_live_controls() {
        let snapshot = AllQuotaWatchSnapshot::Error {
            updated: "fixture timestamp".to_string(),
            message: "load failed".to_string(),
        };
        let output = render_all_quota_watch_snapshot(
            &snapshot,
            false,
            0,
            QuotaReportSort::Remaining,
            QuotaProviderFilter::All,
            false,
        );

        assert!(output.contains("load failed"));
        assert!(!output.contains("fixture timestamp"));
        assert!(!output.contains("Quota Watch"));
    }

    #[test]
    fn profile_watch_text_renders_reset_details_on_request() {
        let quota = Ok(ProviderQuotaSnapshot::OpenAi(test_openai_usage_with_windows(
            20, 30, 1_800_000_000,
        )));

        let compact = render_profile_quota_watch_output("main", &quota, false);
        let detail = render_profile_quota_watch_output("main", &quota, true);

        assert!(compact.contains("Quota main"));
        assert!(!compact.contains("Reset:"));
        assert!(detail.contains("Reset"));
        assert!(detail.contains("5h") && detail.contains("weekly"));
    }

    #[test]
    fn all_quota_watch_output_filters_reports_by_provider() {
        let reports = vec![
            test_quota_report_with_provider(
                "openai-main",
                ProfileProvider::Openai,
                Ok(test_usage("main@example.com")),
            ),
            test_quota_report_with_provider(
                "gemini-main",
                ProfileProvider::Gemini {
                    email: "gemini@example.com".to_string(),
                    project_id: Some("test-project".to_string()),
                },
                Ok(test_gemini_quota("gemini@example.com")),
            ),
        ];

        let output = render_all_quota_watch_report_output(
            &reports,
            true,
            0,
            QuotaReportSort::Remaining,
            QuotaProviderFilter::Gemini,
            false,
        );

        println!("DEBUG OUTPUT:\n{}", output);

        assert!(output.contains("filter: gemini"));
        assert!(output.contains("gemini-main"));
        assert!(!output.contains("openai-main"));
    }

    #[test]
    fn all_quota_watch_output_filters_imported_copilot_profiles() {
        let reports = vec![
            test_quota_report_with_provider(
                "openai-main",
                ProfileProvider::Openai,
                Ok(test_usage("main@example.com")),
            ),
            test_quota_report_with_provider(
                "copilot-main",
                ProfileProvider::Copilot {
                    host: "github.com".to_string(),
                    login: "octo".to_string(),
                    api_url: "https://api.githubcopilot.com".to_string(),
                    access_type_sku: None,
                    copilot_plan: None,
                },
                Err("quota unavailable in test".to_string()),
            ),
        ];

        let output = render_all_quota_watch_report_output(
            &reports,
            true,
            0,
            QuotaReportSort::Remaining,
            QuotaProviderFilter::Copilot,
            true,
        );

        assert!(output.contains("filter: copilot"));
        assert!(output.contains("provider fixed"));
        assert!(output.contains("copilot-main"));
        assert!(!output.contains("openai-main"));
    }

    #[test]
    fn all_quota_watch_output_keeps_agy_success_and_error_reports_visible() {
        let reports = vec![
            test_quota_report_with_provider(
                "agy:success@example.com",
                ProfileProvider::Agy {
                    account: Some("success@example.com".to_string()),
                },
                Ok(ProviderQuotaSnapshot::External(ExternalQuotaInfo {
                    provider: "Anti-Gravity".to_string(),
                    account: Some("success@example.com".to_string()),
                    plan: None,
                    status: "Ready".to_string(),
                    main: "quota information available".to_string(),
                    reset: None,
                    available: Some(true),
                    details: Vec::new(),
                })),
            ),
            test_quota_report_with_provider(
                "agy",
                ProfileProvider::Agy { account: None },
                Err("agy unavailable in test".to_string()),
            ),
        ];

        let output = render_all_quota_watch_report_output(
            &reports,
            true,
            0,
            QuotaReportSort::Remaining,
            QuotaProviderFilter::Agy,
            true,
        );

        assert!(output.contains("filter: agy"));
        assert!(output.contains("agy:success@example.com"));
        assert!(output.contains("Error unavailable"));
        assert!(!output.contains("No quota profiles."));
    }
