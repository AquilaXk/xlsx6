#[cfg(test)]
use super::*;

/// Deterministic xorshift64 + Box-Muller standard normal generator for reproducible tests.
struct DeterministicRng(u64);
impl DeterministicRng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn next_uniform(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
    }
    fn next_normal(&mut self) -> f64 {
        let u1 = self.next_uniform().max(1e-12);
        let u2 = self.next_uniform();
        (-2.0 * u1.ln()).sqrt() * (TWO_PI * u2).cos()
    }
}

#[test]
fn acf_pacf_and_ljung_box_identify_ar1_and_white_noise() {
    let mut rng = DeterministicRng::new(42);
    let n = 800;
    let phi_true = 0.75;
    let mut ar1 = vec![0.0; n];
    for t in 1..n {
        ar1[t] = phi_true * ar1[t - 1] + rng.next_normal();
    }

    let acf_res = acf(&ar1, 10).unwrap();
    assert!((acf_res.acf[0] - 1.0).abs() < 1e-12);
    // Theoretical AR(1) ACF decays as phi^k
    assert!((acf_res.acf[1] - phi_true).abs() < 0.08);
    assert!((acf_res.acf[2] - phi_true * phi_true).abs() < 0.10);

    let pacf_res = pacf(&ar1, 10).unwrap();
    assert!((pacf_res.pacf[1] - phi_true).abs() < 0.08);
    // PACF cuts off after lag 1
    assert!(pacf_res.pacf[2].abs() < 0.12);
    assert!(pacf_res.pacf[3].abs() < 0.12);

    // Ljung-Box strongly rejects white noise on AR(1)
    let lb_ar = ljung_box_test(&ar1, 10, 0).unwrap();
    assert!(lb_ar.p_value < 1e-6);

    // White noise should NOT be rejected by Ljung-Box
    let wn: Vec<f64> = (0..600).map(|_| rng.next_normal()).collect();
    let lb_wn = ljung_box_test(&wn, 10, 0).unwrap();
    assert!(lb_wn.p_value > 0.05);

    // FFT autocorr matches sample ACF closely
    let fast_acf = fft_autocorr(&ar1).unwrap();
    for (&fa, &aa) in fast_acf.iter().zip(&acf_res.acf).take(10) {
        assert!((fa - aa).abs() < 1e-10);
    }
}

#[test]
fn diff_undiff_roundtrip_and_adf_distinguishes_stationary_from_random_walk() {
    let series: Vec<f64> = (0..40)
        .map(|t| 10.0 + 0.5 * (t as f64) + 3.0 * (TWO_PI * (t as f64) / 4.0).sin())
        .collect();
    let (diffed, hist) = diff_series(&series, 1, 1, 4).unwrap();
    let restored = undiff_series(&diffed, &hist).unwrap();
    assert_eq!(restored.len(), series.len());
    for (a, b) in series.iter().zip(restored.iter()) {
        assert!((a - b).abs() < 1e-11);
    }

    // Stationary AR(1) vs Random Walk unit-root ADF test
    let mut rng = DeterministicRng::new(1001);
    let mut stationary = vec![0.0; 300];
    let mut rw = vec![0.0; 300];
    for t in 1..300 {
        let e = rng.next_normal();
        stationary[t] = 0.4 * stationary[t - 1] + e;
        rw[t] = rw[t - 1] + e;
    }
    let adf_stat = adf_test(&stationary, Some(1), AdfRegressionKind::Constant).unwrap();
    assert!(adf_stat.reject_unit_root_5pct);
    assert!(adf_stat.tau_stat < adf_stat.critical_5pct);

    let adf_rw = adf_test(&rw, Some(1), AdfRegressionKind::Constant).unwrap();
    assert!(!adf_rw.reject_unit_root_5pct);

    // KPSS complements ADF: fails to reject stationarity on stationary, rejects on RW
    let kpss_stat = kpss_test(&stationary, false, None).unwrap();
    assert!(!kpss_stat.reject_stationarity_5pct);
    let kpss_rw = kpss_test(&rw, false, None).unwrap();
    assert!(kpss_rw.reject_stationarity_5pct);
}

#[test]
fn ar_yule_walker_burg_and_order_selection_recover_ar2() {
    let mut rng = DeterministicRng::new(777);
    let n = 1000;
    let phi1 = 0.6;
    let phi2 = -0.35;
    let mut y = vec![0.0; n];
    for t in 2..n {
        y[t] = 2.0 + phi1 * y[t - 1] + phi2 * y[t - 2] + rng.next_normal();
    }

    let yw = fit_ar_yule_walker(&y, 2).unwrap();
    let burg = fit_ar_burg(&y, 2).unwrap();
    assert!(yw.is_stationary && burg.is_stationary);
    assert!((yw.phi[0] - phi1).abs() < 0.08);
    assert!((yw.phi[1] - phi2).abs() < 0.08);
    assert!((burg.phi[0] - phi1).abs() < 0.08);
    assert!((burg.phi[1] - phi2).abs() < 0.08);

    let sel = select_ar_order(&y, 5, ArEstimationMethod::Burg, InfoCriterion::Bic).unwrap();
    assert_eq!(sel.best_order, 2);

    let fc = ar_forecast(&burg, &y, 5, 0.95).unwrap();
    assert_eq!(fc.point.len(), 5);
    for h in 0..5 {
        assert!(fc.lower[h] < fc.point[h] && fc.point[h] < fc.upper[h]);
    }
    assert!(fc.std_error[4] > fc.std_error[0]);
}

#[test]
fn arima_estimation_and_forecast_intervals_work() {
    let mut rng = DeterministicRng::new(2026);
    let n = 400;
    let mut eps = vec![0.0; n];
    let mut y_diff = vec![0.0; n];
    for t in 1..n {
        eps[t] = rng.next_normal();
        y_diff[t] = 0.55 * y_diff[t - 1] + eps[t] + 0.4 * eps[t - 1];
    }
    // Integrate once -> ARIMA(1, 1, 1)
    let mut y = vec![100.0; n];
    for t in 1..n {
        y[t] = y[t - 1] + y_diff[t];
    }

    let model = fit_arima(&y, 1, 1, 1, false).unwrap();
    assert!((model.ar_coeffs[0] - 0.55).abs() < 0.20);
    assert!((model.ma_coeffs[0] - 0.40).abs() < 0.20);
    assert!((model.sigma2 - 1.0).abs() < 0.35);

    let fc = arima_forecast(&model, 6, 0.95).unwrap();
    assert_eq!(fc.point.len(), 6);
    // For an I(1) integrated process, prediction interval width grows monotonically with horizon
    for h in 1..6 {
        assert!(fc.std_error[h] > fc.std_error[h - 1]);
        assert!(fc.lower[h] < fc.point[h] && fc.point[h] < fc.upper[h]);
    }
}

#[test]
fn stl_recovers_synthetic_trend_and_seasonality_with_outlier_robustness() {
    let period = 12usize;
    let n = 12 * 8;
    let mut true_trend = Vec::with_capacity(n);
    let mut true_seasonal = Vec::with_capacity(n);
    let mut y = Vec::with_capacity(n);
    for t in 0..n {
        let tr = 50.0 + 0.4 * (t as f64);
        let se = 8.0 * (TWO_PI * (t as f64) / (period as f64)).sin()
            + 3.0 * (2.0 * TWO_PI * (t as f64) / (period as f64)).cos();
        true_trend.push(tr);
        true_seasonal.push(se);
        y.push(tr + se);
    }
    // Inject a sharp spike outlier at index 42
    y[42] += 45.0;

    let cfg = StlConfig::robust(period);
    let decomp = stl_decompose(&y, &cfg).unwrap();
    // Exact additive identity
    for (i, &yi) in y.iter().enumerate() {
        let recon = decomp.trend[i] + decomp.seasonal[i] + decomp.remainder[i];
        assert!((recon - yi).abs() < 1e-10);
    }
    // Robust outer iterations downweight the outlier near zero
    assert!(decomp.robustness_weights[42] < 0.05);
    // Interior trend & seasonal accuracy away from outlier
    let mut trend_err = 0.0;
    let mut seas_err = 0.0;
    for i in 12..(n - 12) {
        if i == 42 {
            continue;
        }
        trend_err += (decomp.trend[i] - true_trend[i]).abs();
        seas_err += (decomp.seasonal[i] - true_seasonal[i]).abs();
    }
    let count = (n - 25) as f64;
    assert!(trend_err / count < 0.6);
    assert!(seas_err / count < 0.6);

    let (ft, fs) = stl_strength_metrics(&decomp);
    assert!(ft > 0.7 && fs > 0.5);
}

#[test]
fn kalman_filter_and_rts_smoother_track_2d_linear_trend_with_missing_obs() {
    let mut rng = DeterministicRng::new(999);
    let n = 120;
    let true_slope = 0.5;
    let mut true_level = Vec::with_capacity(n);
    let mut obs: Vec<Option<Vec<f64>>> = Vec::with_capacity(n);
    let mut lvl = 10.0;
    for t in 0..n {
        lvl += true_slope + 0.05 * rng.next_normal();
        true_level.push(lvl);
        if t == 40 || t == 41 || t == 80 {
            obs.push(None);
        } else {
            obs.push(Some(vec![lvl + 1.5 * rng.next_normal()]));
        }
    }

    let kf = KalmanFilter::local_linear_trend(0.01, 0.001, 2.25, 10.0, 0.0, 10.0).unwrap();
    let filt = kf.filter(&obs, None).unwrap();
    assert!(filt.log_likelihood.is_finite());
    assert_eq!(filt.n_observed_scalars, n - 3);

    let smooth = kf.smooth(&filt).unwrap();
    // RTS smoother should have strictly smaller (or equal) MSE and variance than forward filter
    let mut mse_filt = 0.0;
    let mut mse_smooth = 0.0;
    for (t, &tl) in true_level.iter().enumerate().skip(10) {
        let ef = filt.steps[t].x_filt[0] - tl;
        let es = smooth.x_smooth[t][0] - tl;
        mse_filt += ef * ef;
        mse_smooth += es * es;
        assert!(smooth.p_smooth[t].get(0, 0) <= filt.steps[t].p_filt.get(0, 0) + 1e-10);
    }
    assert!(mse_smooth < mse_filt);
    // Smoothed slope converges close to true slope 0.5
    assert!((smooth.x_smooth[n - 1][1] - true_slope).abs() < 0.15);

    let fc = kf.forecast(&filt, 5, None).unwrap();
    assert_eq!(fc.obs_mean.len(), 5);
    assert!(fc.obs_mean[4][0] > fc.obs_mean[0][0]);
}

#[test]
fn hodrick_prescott_pentadiagonal_solver_matches_linear_trend_and_extracts_cycle() {
    // Exact linear trend should have zero cycle everywhere
    let linear: Vec<f64> = (0..100).map(|t| 5.0 + 2.5 * (t as f64)).collect();
    let hp_lin = hodrick_prescott_filter(&linear, 1600.0).unwrap();
    for &c in &hp_lin.cycle {
        assert!(c.abs() < 1e-9);
    }

    // Trend + high-frequency cycle separated cleanly
    let n = 200;
    let mut series = Vec::with_capacity(n);
    for t in 0..n {
        let tr = 100.0 + 0.5 * (t as f64);
        let cyc = 4.0 * (TWO_PI * (t as f64) / 10.0).sin();
        series.push(tr + cyc);
    }
    let hp = hodrick_prescott_filter(&series, 1600.0).unwrap();
    for (i, &si) in series.iter().enumerate() {
        assert!((hp.trend[i] + hp.cycle[i] - si).abs() < 1e-11);
    }
    // In interior, cycle recovers sinusoid accurately
    let interior_err: f64 = (20..180)
        .map(|t| {
            let expected = 4.0 * (TWO_PI * (t as f64) / 10.0).sin();
            (hp.cycle[t] - expected).abs()
        })
        .sum::<f64>()
        / 160.0;
    assert!(interior_err < 0.35);
}

#[test]
fn garch11_recovers_volatility_clustering_and_forecasts_mean_reversion() {
    let mut rng = DeterministicRng::new(314159);
    let n = 1500;
    let omega_true = 0.05;
    let alpha_true = 0.12;
    let beta_true = 0.80;
    let mut h: f64 = omega_true / (1.0 - alpha_true - beta_true);
    let mut returns = Vec::with_capacity(n);
    for _ in 0..n {
        let r = h.sqrt() * rng.next_normal();
        returns.push(r);
        h = omega_true + alpha_true * r * r + beta_true * h;
    }

    // ARCH-LM test should detect strong volatility clustering
    let arch = arch_lm_test(&returns, 5).unwrap();
    assert!(arch.p_value < 0.01);

    let model = fit_garch11(&returns, false).unwrap();
    assert!(model.is_covariance_stationary);
    assert!((model.persistence - (alpha_true + beta_true)).abs() < 0.08);
    assert!((model.alpha - alpha_true).abs() < 0.08);
    assert!((model.beta - beta_true).abs() < 0.10);

    // Forecast from high-volatility shock should mean-revert monotonically toward unconditional_var
    let high_shock_var = model.unconditional_var * 4.0;
    let fc = garch11_forecast(&model, 0.0, high_shock_var, 40, 252.0).unwrap();
    assert!(fc.horizon_var[39] < fc.horizon_var[0]);
    assert!(
        (fc.horizon_var[39] - model.unconditional_var).abs()
            < (fc.horizon_var[0] - model.unconditional_var).abs()
    );
}

#[test]
fn fft_ifft_exact_for_power_of_two_and_prime_lengths_plus_welch_psd() {
    // Test radix-2 (N=64), composite non-pow2 (N=30), and prime lengths (N=17, N=37)
    for &n in &[1usize, 17, 30, 37, 64] {
        let signal: Vec<Complex64> = (0..n)
            .map(|i| Complex64::new((i as f64 * 0.7).sin(), (i as f64 * 0.3).cos()))
            .collect();
        let spec = fft(&signal);
        let recon = ifft(&spec);
        assert_eq!(recon.len(), n);
        for (orig, rec) in signal.iter().zip(recon.iter()) {
            assert!((orig.re - rec.re).abs() < 1e-10);
            assert!((orig.im - rec.im).abs() < 1e-10);
        }
        // Verify Parseval's theorem: sum |x|^2 = (1/N) sum |X|^2
        let time_energy: f64 = signal.iter().map(|c| c.norm_sq()).sum();
        let freq_energy: f64 = spec.iter().map(|c| c.norm_sq()).sum::<f64>() / (n as f64);
        assert!((time_energy - freq_energy).abs() < 1e-9);
    }

    // Verify rfft/irfft roundtrip on odd length
    let real_sig: Vec<f64> = (0..53).map(|i| (i as f64 * 0.25).cos() + 0.5).collect();
    let half = rfft(&real_sig);
    let back = irfft(&half, real_sig.len()).unwrap();
    for (a, b) in real_sig.iter().zip(back.iter()) {
        assert!((a - b).abs() < 1e-10);
    }

    // Welch PSD detects dual-tone 10 Hz + 25 Hz signal at 200 Hz sampling rate
    let fs = 200.0;
    let n = 1024;
    let sig: Vec<f64> = (0..n)
        .map(|i| {
            let t = (i as f64) / fs;
            3.0 * (TWO_PI * 10.0 * t).sin() + 1.5 * (TWO_PI * 25.0 * t).cos()
        })
        .collect();
    let psd = welch_psd(&sig, fs, 256, 128, WindowKind::Hann, false).unwrap();
    assert!((psd.peak_frequency - 10.0).abs() < 1.0);
    let peaks = dominant_frequencies(&psd, 2);
    assert_eq!(peaks.len(), 2);
    assert!((peaks[0].0 - 10.0).abs() < 0.6);
    assert!((peaks[1].0 - 25.0).abs() < 0.6);

    // Parseval consistency: integrated PSD ~ signal variance (3^2/2 + 1.5^2/2 = 5.625)
    assert!((psd.total_power - 5.625).abs() < 0.5);
}
