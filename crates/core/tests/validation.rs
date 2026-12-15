use xptera_core::{
    BatteryHealthMode, CoreError, EcSleepState, FanSensitivity, GpuMode, PerformanceMode,
    PowerLimits,
};

#[test]
fn power_limits_are_monotonic() {
    let limits = PowerLimits {
        spl: 65,
        sppt: 65,
        fppt: 85,
        tjmax: 95,
        tjmax_enabled: true,
    };
    assert!(limits.validate().is_ok());
}

#[test]
fn power_limits_reject_inversion() {
    let limits = PowerLimits {
        spl: 85,
        sppt: 65,
        fppt: 65,
        tjmax: 95,
        tjmax_enabled: false,
    };
    assert_eq!(limits.validate().unwrap_err(), CoreError::InvalidArgument);
}

#[test]
fn power_limits_enforce_ec_0109_bounds() {
    // EC 0x9CFB Custom AC minimums: SPL >= 25, sPPT >= 25, fPPT >= 30
    assert!(PowerLimits {
        spl: 25,
        sppt: 25,
        fppt: 30,
        tjmax: 120,
        tjmax_enabled: false,
    }
    .validate()
    .is_ok());

    assert_eq!(
        PowerLimits {
            spl: 24,
            sppt: 25,
            fppt: 30,
            tjmax: 95,
            tjmax_enabled: false,
        }
        .validate()
        .unwrap_err(),
        CoreError::InvalidArgument
    );

    assert_eq!(
        PowerLimits {
            spl: 25,
            sppt: 25,
            fppt: 29,
            tjmax: 95,
            tjmax_enabled: false,
        }
        .validate()
        .unwrap_err(),
        CoreError::InvalidArgument
    );

    // EC 0x9C78 overheat cutoff requires >= 86 C when enabled (<= 85 ignored by firmware)
    assert_eq!(
        PowerLimits {
            spl: 45,
            sppt: 55,
            fppt: 75,
            tjmax: 85,
            tjmax_enabled: true,
        }
        .validate()
        .unwrap_err(),
        CoreError::InvalidArgument
    );
    assert!(PowerLimits {
        spl: 45,
        sppt: 55,
        fppt: 75,
        tjmax: 86,
        tjmax_enabled: true,
    }
    .validate()
    .is_ok());
}

#[test]
fn fan_sensitivity_matches_ec_pwm_ramp_polarity() {
    assert_eq!(FanSensitivity::Default.code(), 0);
    assert_eq!(FanSensitivity::Slow.code(), 1);
    assert_eq!(FanSensitivity::Fast.code(), 3);
    assert_eq!(FanSensitivity::from_code(0), Some(FanSensitivity::Default));
    assert_eq!(FanSensitivity::from_code(1), Some(FanSensitivity::Slow));
    assert_eq!(FanSensitivity::from_code(3), Some(FanSensitivity::Fast));
    assert_eq!(FanSensitivity::from_code(2), None);
}

#[test]
fn ec_sleep_days_match_ec_0109_bounds() {
    assert!(EcSleepState {
        enabled: true,
        days: 1,
    }
    .validate()
    .is_ok());
    assert!(EcSleepState {
        enabled: true,
        days: 60,
    }
    .validate()
    .is_ok());
    assert_eq!(
        EcSleepState {
            enabled: true,
            days: 0,
        }
        .validate()
        .unwrap_err(),
        CoreError::InvalidArgument
    );
    assert_eq!(
        EcSleepState {
            enabled: true,
            days: 61,
        }
        .validate()
        .unwrap_err(),
        CoreError::InvalidArgument
    );
    assert!(EcSleepState {
        enabled: false,
        days: 0,
    }
    .validate()
    .is_ok());
}

#[test]
fn mode_codes_round_trip() {
    for code in 0..=5 {
        let mode = PerformanceMode::from_code(code).unwrap();
        assert_eq!(mode.code(), code);
    }
    assert!(PerformanceMode::from_code(6).is_none());
}

#[test]
fn battery_health_codes_round_trip() {
    for code in [0, 171, 118] {
        let mode = BatteryHealthMode::from_code(code).unwrap();
        assert_eq!(mode.code(), code);
    }
}

#[test]
fn gpu_mode_codes_match_ec_spec() {
    assert_eq!(GpuMode::Hybrid.code(), 0);
    assert_eq!(GpuMode::Discrete.code(), 1);
    assert_eq!(GpuMode::Integrated.code(), 3);
    assert_eq!(GpuMode::from_code(0), GpuMode::Hybrid);
    assert_eq!(GpuMode::from_code(1), GpuMode::Discrete);
    assert_eq!(GpuMode::from_code(3), GpuMode::Integrated);
}

#[test]
fn performance_mode_safe_request_matches_power_policy() {
    assert_eq!(PerformanceMode::default_for_power(true), PerformanceMode::Balanced);
    assert_eq!(
        PerformanceMode::default_for_power(false),
        PerformanceMode::QuietBattery
    );

    // AC accepts all 4 AC modes and promotes battery codes back to AC equivalents.
    assert_eq!(PerformanceMode::QuietBattery.safe_request(true), PerformanceMode::Quiet);
    assert_eq!(
        PerformanceMode::BalancedBattery.safe_request(true),
        PerformanceMode::Balanced
    );
    assert_eq!(
        PerformanceMode::Performance.safe_request(true),
        PerformanceMode::Performance
    );
    assert_eq!(PerformanceMode::Custom.safe_request(true), PerformanceMode::Custom);

    // Battery allows QuietBattery <-> BalancedBattery, while AC-only Performance/Custom fall back
    // to QuietBattery (matching official ControlCenter Page1.PowerChanged).
    assert_eq!(
        PerformanceMode::Quiet.safe_request(false),
        PerformanceMode::QuietBattery
    );
    assert_eq!(
        PerformanceMode::Balanced.safe_request(false),
        PerformanceMode::BalancedBattery
    );
    assert_eq!(
        PerformanceMode::Performance.safe_request(false),
        PerformanceMode::QuietBattery
    );
    assert_eq!(
        PerformanceMode::Custom.safe_request(false),
        PerformanceMode::QuietBattery
    );
    assert_eq!(
        PerformanceMode::QuietBattery.safe_request(false),
        PerformanceMode::QuietBattery
    );
    assert_eq!(
        PerformanceMode::BalancedBattery.safe_request(false),
        PerformanceMode::BalancedBattery
    );
}
