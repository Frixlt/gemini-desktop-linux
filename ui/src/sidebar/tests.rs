#[cfg(test)]
mod usage_ring_tests {
    use super::*;
use crate::sidebar::*;
    use crate::sidebar::usage_ring::*;

    #[test]
    fn extract_usage_ring_summary_maps_5h_and_weekly_limits() {
        let info = UsageInfo {
            buckets: vec![
                UsageBucket {
                    label: "Current usage".into(),
                    used_ratio: 0.89,
                    reset_at_unix: 1_700_000_540,
                    ..Default::default()
                },
                UsageBucket {
                    label: "Weekly limit".into(),
                    used_ratio: 0.37,
                    reset_at_unix: 1_700_200_000,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let s = extract_usage_ring_summary(Some(&info));
        assert!(s.has_data);
        assert!((s.five_hour_remaining - 0.11).abs() < 0.001);
        assert!(!s.five_hour_exhausted);
        assert_eq!(s.five_hour_reset_at_unix, 1_700_000_540);
        assert!((s.weekly_remaining - 0.63).abs() < 0.001);
        assert!(!s.weekly_exhausted);
        assert_eq!(s.weekly_reset_at_unix, 1_700_200_000);
    }

    #[test]
    fn extract_usage_ring_summary_flags_exhausted_states() {
        let info = UsageInfo {
            buckets: vec![
                UsageBucket {
                    label: "Current usage".into(),
                    used_ratio: 1.0,
                    reset_at_unix: 123,
                    ..Default::default()
                },
                UsageBucket {
                    label: "Weekly limit".into(),
                    used_ratio: 1.0,
                    reset_at_unix: 456,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let s = extract_usage_ring_summary(Some(&info));
        assert!(s.five_hour_exhausted);
        assert!(s.weekly_exhausted);
    }
}

