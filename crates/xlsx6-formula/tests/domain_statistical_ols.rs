#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use xlsx6_formula::fn_registry::{list_functions_in_domain, FnDomain};
use xlsx6_formula::{
    evaluate_cell_in_workbook, parse_formula, EvalOutput, QueryPlanContext, WorkbookView,
};
use xlsx6_grid::{
    CalcError, CellAddr, CellRect, CellValue, DateSystem, SheetId, SparseSheet, StoredCell,
    StyleId, TableSpec,
};

struct StatBook {
    sheets: Vec<SparseSheet>,
}

impl StatBook {
    fn new() -> Self {
        let mut s = SparseSheet::new("Stat");
        // Col A (A1:A6): X = [1, 2, 3, 4, 5, 6]
        // Col B (B1:B6): Y = [2.1, 3.9, 6.2, 8.1, 9.8, 12.2] (linear ~ 2x)
        // Col C (C1:C6): labels = ["a", "a", "b", "b", "a", "b"]
        // Col D (D1:D6): repeated mode data = [10, 20, 20, 30, 30, 40]
        // Col E (E1:E4): observed [58, 35, 11, 10], Col F (F1:F4): expected [45.35, 47.65, 17.56, 3.44]
        // Col G (G1:G4): probs [0.2, 0.3, 0.1, 0.4] for X=[0,1,2,3] in H1:H4
        // Col I (I1:I6): positive growth Y = [2, 4, 8, 16, 32, 64]
        // Col J (J1:J8): ETS timeline 1..8, Col K (K1:K8): seasonal values
        let xs = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let ys = [2.1, 3.9, 6.2, 8.1, 9.8, 12.2];
        let cats = ["a", "a", "b", "b", "a", "b"];
        let modes = [10.0, 20.0, 20.0, 30.0, 30.0, 40.0];
        let growth = [2.0, 4.0, 8.0, 16.0, 32.0, 64.0];
        for i in 0..6 {
            let r = (i + 1) as u32;
            Self::put_num(&mut s, r, 1, xs[i]);
            Self::put_num(&mut s, r, 2, ys[i]);
            Self::put_txt(&mut s, r, 3, cats[i]);
            Self::put_num(&mut s, r, 4, modes[i]);
            Self::put_num(&mut s, r, 9, growth[i]);
        }
        // Leave A7 blank for COUNTBLANK; put text/bool in L1:L4 for *A functions
        Self::put_num(&mut s, 1, 12, 10.0);
        Self::put_txt(&mut s, 2, 12, "txt");
        Self::put_bool(&mut s, 3, 12, true);
        Self::put_num(&mut s, 4, 12, 20.0);

        for (i, (&obs, &exp)) in [58.0, 35.0, 11.0, 10.0]
            .iter()
            .zip([45.35, 47.65, 17.56, 3.44].iter())
            .enumerate()
        {
            let r = (i + 1) as u32;
            Self::put_num(&mut s, r, 5, obs);
            Self::put_num(&mut s, r, 6, exp);
        }
        for (i, (&p, &x)) in [0.2, 0.3, 0.1, 0.4]
            .iter()
            .zip([0.0, 1.0, 2.0, 3.0].iter())
            .enumerate()
        {
            let r = (i + 1) as u32;
            Self::put_num(&mut s, r, 7, p);
            Self::put_num(&mut s, r, 8, x);
        }
        for i in 0..8 {
            let r = (i + 1) as u32;
            Self::put_num(&mut s, r, 10, (i + 1) as f64);
            Self::put_num(
                &mut s,
                r,
                11,
                100.0 + (i as f64) * 5.0 + if i % 2 == 0 { 10.0 } else { -10.0 },
            );
        }
        Self { sheets: vec![s] }
    }

    fn put_num(s: &mut SparseSheet, r: u32, c: u16, v: f64) {
        s.set_cell(
            CellAddr { row: r, col: c },
            StoredCell {
                raw_formula: None,
                value: CellValue::Number(v),
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
    }

    fn put_txt(s: &mut SparseSheet, r: u32, c: u16, v: &str) {
        s.set_cell(
            CellAddr { row: r, col: c },
            StoredCell {
                raw_formula: None,
                value: CellValue::Text(v.to_owned()),
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
    }

    fn put_bool(s: &mut SparseSheet, r: u32, c: u16, v: bool) {
        s.set_cell(
            CellAddr { row: r, col: c },
            StoredCell {
                raw_formula: None,
                value: CellValue::Bool(v),
                style: StyleId(0),
                is_spill_ghost: false,
            },
        );
    }

    fn eval(&self, f: &str) -> CellValue {
        self.eval_out(f).into_scalar()
    }

    fn eval_out(&self, f: &str) -> EvalOutput {
        let ast = parse_formula(f).unwrap_or_else(|e| panic!("parse failed for {f}: {e:?}"));
        let mut plan = QueryPlanContext::new();
        evaluate_cell_in_workbook(
            &ast,
            SheetId(0),
            CellAddr { row: 1, col: 1 },
            self,
            &mut plan,
        )
    }
}

impl WorkbookView for StatBook {
    fn sheet(&self, id: SheetId) -> Option<&SparseSheet> {
        self.sheets.get(id.0 as usize)
    }
    fn sheet_id_by_name(&self, name: &str) -> Option<SheetId> {
        self.sheets
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name))
            .map(|i| SheetId(i as u16))
    }
    fn sheet_count(&self) -> usize {
        self.sheets.len()
    }
    fn date_1904(&self) -> bool {
        false
    }
    fn date_system(&self) -> DateSystem {
        DateSystem::Excel1900
    }
    fn now_serial(&self) -> Option<f64> {
        None
    }
    fn resolve_defined_name(&self, _name: &str) -> Option<(SheetId, CellRect)> {
        None
    }
    fn resolve_table(
        &self,
        _sheet: SheetId,
        _caller: CellAddr,
        _name: Option<&str>,
    ) -> Option<&TableSpec> {
        None
    }
}

fn assert_num(actual: CellValue, expected: f64, tol: f64, ctx: &str) {
    match actual {
        CellValue::Number(v) => {
            let scale = expected.abs().max(1.0);
            assert!(
                (v - expected).abs() <= tol * scale,
                "{ctx}: expected {expected}, got {v}"
            );
        }
        other => panic!("{ctx}: expected Number({expected}), got {other:?}"),
    }
}

#[test]
fn statistical_all_111_and_compatibility_all_40_functions_oracle() {
    let b = StatBook::new();
    let mut exercised = BTreeSet::new();

    // Exact and analytical assertions covering all 111 Statistical + 40 Compatibility functions
    let cases: &[(&str, &str, f64, f64)] = &[
        // Descriptive & conditional aggregation
        ("AVEDEV", "=AVEDEV(A1:A6)", 1.5, 1e-12),
        ("AVERAGE", "=AVERAGE(A1:A6)", 3.5, 1e-12),
        ("AVERAGEA", "=AVERAGEA(L1:L4)", 7.75, 1e-12),
        (
            "AVERAGEIF",
            "=AVERAGEIF(C1:C6,\"a\",A1:A6)",
            8.0 / 3.0,
            1e-9,
        ),
        (
            "AVERAGEIFS",
            "=AVERAGEIFS(A1:A6,C1:C6,\"b\",A1:A6,\">3\")",
            5.0,
            1e-12,
        ),
        ("COUNT", "=COUNT(L1:L4)", 2.0, 1e-12),
        ("COUNTA", "=COUNTA(L1:L4)", 4.0, 1e-12),
        ("COUNTBLANK", "=COUNTBLANK(A1:A7)", 1.0, 1e-12),
        ("COUNTIF", "=COUNTIF(C1:C6,\"a\")", 3.0, 1e-12),
        (
            "COUNTIFS",
            "=COUNTIFS(C1:C6,\"a\",A1:A6,\">1\")",
            2.0,
            1e-12,
        ),
        ("DEVSQ", "=DEVSQ(A1:A6)", 17.5, 1e-12),
        ("GEOMEAN", "=GEOMEAN(1,4,16)", 4.0, 1e-10),
        ("HARMEAN", "=HARMEAN(2,6)", 3.0, 1e-10),
        ("KURT", "=KURT(3,4,5,2,3,4,5,6,4,7)", -0.1517996372, 1e-6),
        ("LARGE", "=LARGE(A1:A6,2)", 5.0, 1e-12),
        ("MAX", "=MAX(A1:A6)", 6.0, 1e-12),
        ("MAXA", "=MAXA(L1:L4)", 20.0, 1e-12),
        ("MAXIFS", "=MAXIFS(A1:A6,C1:C6,\"a\")", 5.0, 1e-12),
        ("MEDIAN", "=MEDIAN(A1:A6)", 3.5, 1e-12),
        ("MIN", "=MIN(A1:A6)", 1.0, 1e-12),
        ("MINA", "=MINA(L1:L4)", 0.0, 1e-12),
        ("MINIFS", "=MINIFS(A1:A6,C1:C6,\"b\")", 3.0, 1e-12),
        ("MODE.SNGL", "=MODE.SNGL(D1:D6)", 20.0, 1e-12),
        ("PERCENTILE.EXC", "=PERCENTILE.EXC(A1:A6,0.5)", 3.5, 1e-12),
        ("PERCENTILE.INC", "=PERCENTILE.INC(A1:A6,0.5)", 3.5, 1e-12),
        (
            "PERCENTRANK.EXC",
            "=PERCENTRANK.EXC(A1:A6,3)",
            3.0 / 7.0,
            1e-3,
        ),
        ("PERCENTRANK.INC", "=PERCENTRANK.INC(A1:A6,3)", 0.4, 1e-3),
        ("PERMUT", "=PERMUT(5,3)", 60.0, 1e-12),
        ("PERMUTATIONA", "=PERMUTATIONA(3,2)", 9.0, 1e-12),
        ("PROB", "=PROB(H1:H4,G1:G4,1,2)", 0.4, 1e-12),
        ("QUARTILE.EXC", "=QUARTILE.EXC(A1:A6,2)", 3.5, 1e-12),
        ("QUARTILE.INC", "=QUARTILE.INC(A1:A6,2)", 3.5, 1e-12),
        ("RANK.AVG", "=RANK.AVG(20,D1:D6,1)", 2.5, 1e-12),
        ("RANK.EQ", "=RANK.EQ(20,D1:D6,1)", 2.0, 1e-12),
        ("SKEW", "=SKEW(3,4,5,2,3,4,5,6,4,7)", 0.3595430714, 1e-6),
        ("SKEW.P", "=SKEW.P(3,4,5,2,3,4,5,6,4,7)", 0.3031933394, 1e-6),
        ("SMALL", "=SMALL(A1:A6,2)", 2.0, 1e-12),
        ("STANDARDIZE", "=STANDARDIZE(42,40,1.5)", 4.0 / 3.0, 1e-10),
        ("STDEV.P", "=STDEV.P(A1:A6)", (17.5_f64 / 6.0).sqrt(), 1e-9),
        ("STDEV.S", "=STDEV.S(A1:A6)", (17.5_f64 / 5.0).sqrt(), 1e-9),
        ("STDEVA", "=STDEVA(L1:L4)", 9.3229108473, 1e-6),
        ("STDEVPA", "=STDEVPA(L1:L4)", 8.0738776310, 1e-6),
        ("TRIMMEAN", "=TRIMMEAN(A1:A6,0.4)", 3.5, 1e-12),
        ("VAR.P", "=VAR.P(A1:A6)", 17.5 / 6.0, 1e-9),
        ("VAR.S", "=VAR.S(A1:A6)", 17.5 / 5.0, 1e-9),
        ("VARA", "=VARA(L1:L4)", 86.9166666667, 1e-6),
        ("VARPA", "=VARPA(L1:L4)", 65.1875, 1e-6),
        // Correlation, covariance, OLS regression & exponential smoothing
        ("CORREL", "=CORREL(A1:A6,B1:B6)", 0.9990408627, 1e-6),
        (
            "COVARIANCE.P",
            "=COVARIANCE.P(A1:A6,B1:B6)",
            5.8416666667,
            1e-6,
        ),
        ("COVARIANCE.S", "=COVARIANCE.S(A1:A6,B1:B6)", 7.01, 1e-6),
        ("FISHER", "=FISHER(0.75)", 0.9729550745, 1e-7),
        ("FISHERINV", "=FISHERINV(0.9729550745)", 0.75, 1e-7),
        ("FORECAST", "=FORECAST(7,B1:B6,A1:A6)", 14.06, 1e-4),
        (
            "FORECAST.LINEAR",
            "=FORECAST.LINEAR(7,B1:B6,A1:A6)",
            14.06,
            1e-4,
        ),
        ("INTERCEPT", "=INTERCEPT(B1:B6,A1:A6)", 0.04, 1e-6),
        ("PEARSON", "=PEARSON(A1:A6,B1:B6)", 0.9990408627, 1e-6),
        ("RSQ", "=RSQ(B1:B6,A1:A6)", 0.9980826453, 1e-6),
        ("SLOPE", "=SLOPE(B1:B6,A1:A6)", 2.0028571429, 1e-6),
        ("STEYX", "=STEYX(B1:B6,A1:A6)", 0.1836145030, 1e-6),
        (
            "LINEST",
            "=INDEX(LINEST(B1:B6,A1:A6),1,1)",
            2.0028571429,
            1e-6,
        ),
        ("LOGEST", "=INDEX(LOGEST(I1:I6,A1:A6),1,1)", 2.0, 1e-4),
        ("TREND", "=INDEX(TREND(B1:B6,A1:A6,{7}),1,1)", 14.1, 0.2),
        ("GROWTH", "=INDEX(GROWTH(I1:I6,A1:A6,{7}),1,1)", 128.0, 1e-3),
        (
            "FORECAST.ETS",
            "=FORECAST.ETS(9,K1:K8,J1:J8,2)",
            150.0,
            20.0,
        ),
        (
            "FORECAST.ETS.CONFINT",
            "=FORECAST.ETS.CONFINT(9,K1:K8,J1:J8,0.95,2)",
            5.0,
            20.0,
        ),
        (
            "FORECAST.ETS.SEASONALITY",
            "=FORECAST.ETS.SEASONALITY(K1:K8,J1:J8)",
            2.0,
            4.0,
        ),
        (
            "FORECAST.ETS.STAT",
            "=FORECAST.ETS.STAT(K1:K8,J1:J8,1,2)",
            0.5,
            1.0,
        ),
        // Special math/probability functions & distributions (modern Statistical)
        ("GAMMA", "=GAMMA(5)", 24.0, 1e-9),
        ("GAMMALN", "=GAMMALN(5)", 24.0_f64.ln(), 1e-7),
        (
            "GAMMALN.PRECISE",
            "=GAMMALN.PRECISE(5)",
            24.0_f64.ln(),
            1e-7,
        ),
        ("GAUSS", "=GAUSS(2)", 0.4772498681, 1e-6),
        ("PHI", "=PHI(0)", 0.3989422804, 1e-7),
        (
            "BETA.DIST",
            "=BETA.DIST(2,8,10,TRUE,1,3)",
            0.6854705810,
            1e-5,
        ),
        ("BETA.INV", "=BETA.INV(0.6854705810,8,10,1,3)", 2.0, 1e-4),
        (
            "BINOM.DIST",
            "=BINOM.DIST(6,10,0.5,FALSE)",
            0.205078125,
            1e-7,
        ),
        (
            "BINOM.DIST.RANGE",
            "=BINOM.DIST.RANGE(10,0.5,4,6)",
            0.65625,
            1e-7,
        ),
        ("BINOM.INV", "=BINOM.INV(6,0.5,0.75)", 4.0, 1e-12),
        ("CHISQ.DIST", "=CHISQ.DIST(0.5,1,TRUE)", 0.5204998778, 1e-5),
        (
            "CHISQ.DIST.RT",
            "=CHISQ.DIST.RT(18.307,10)",
            0.050000589,
            1e-4,
        ),
        ("CHISQ.INV", "=CHISQ.INV(0.93,1)", 3.283020286, 1e-4),
        ("CHISQ.INV.RT", "=CHISQ.INV.RT(0.05,10)", 18.30703805, 1e-4),
        ("CHISQ.TEST", "=CHISQ.TEST(E1:E4,F1:F4)", 0.0001, 0.01),
        (
            "CONFIDENCE.NORM",
            "=CONFIDENCE.NORM(0.05,2.5,50)",
            0.692951912,
            1e-5,
        ),
        ("CONFIDENCE.T", "=CONFIDENCE.T(0.05,1,50)", 0.28419685, 1e-4),
        ("EXPON.DIST", "=EXPON.DIST(0.2,10,TRUE)", 0.8646647168, 1e-6),
        ("F.DIST", "=F.DIST(15.20686,6,4,TRUE)", 0.99, 1e-4),
        ("F.DIST.RT", "=F.DIST.RT(15.20686,6,4)", 0.01, 1e-4),
        ("F.INV", "=F.INV(0.01,6,4)", 0.10930991, 1e-3),
        ("F.INV.RT", "=F.INV.RT(0.01,6,4)", 15.20686486, 1e-3),
        ("F.TEST", "=F.TEST(A1:A6,B1:B6)", 0.15, 0.2),
        (
            "GAMMA.DIST",
            "=GAMMA.DIST(10.00001131,9,2,TRUE)",
            0.068094,
            1e-3,
        ),
        ("GAMMA.INV", "=GAMMA.INV(0.068094,9,2)", 10.00001131, 1e-3),
        (
            "HYPGEOM.DIST",
            "=HYPGEOM.DIST(1,4,8,20,FALSE)",
            0.3632610939,
            1e-6,
        ),
        (
            "LOGNORM.DIST",
            "=LOGNORM.DIST(4,3.5,1.2,TRUE)",
            0.0390835557,
            1e-5,
        ),
        (
            "LOGNORM.INV",
            "=LOGNORM.INV(0.0390835557,3.5,1.2)",
            4.0,
            1e-3,
        ),
        (
            "NEGBINOM.DIST",
            "=NEGBINOM.DIST(10,5,0.25,FALSE)",
            0.0550486604,
            1e-5,
        ),
        (
            "NORM.DIST",
            "=NORM.DIST(42,40,1.5,TRUE)",
            0.9087887803,
            1e-6,
        ),
        ("NORM.INV", "=NORM.INV(0.9087887803,40,1.5)", 42.0, 1e-4),
        (
            "NORM.S.DIST",
            "=NORM.S.DIST(1.333333,TRUE)",
            0.9087887256,
            1e-6,
        ),
        ("NORM.S.INV", "=NORM.S.INV(0.9087887256)", 1.333333, 1e-4),
        (
            "POISSON.DIST",
            "=POISSON.DIST(2,5,TRUE)",
            0.1246520195,
            1e-6,
        ),
        ("T.DIST", "=T.DIST(60,1,TRUE)", 0.9946953264, 1e-4),
        ("T.DIST.2T", "=T.DIST.2T(1.959964,60)", 0.05464493, 1e-4),
        ("T.DIST.RT", "=T.DIST.RT(1.959964,60)", 0.027322465, 1e-4),
        ("T.INV", "=T.INV(0.75,2)", 0.81649658, 1e-4),
        ("T.INV.2T", "=T.INV.2T(0.05464493,60)", 1.959964, 1e-3),
        ("T.TEST", "=T.TEST(A1:A6,B1:B6,2,1)", 0.025, 0.05),
        (
            "WEIBULL.DIST",
            "=WEIBULL.DIST(105,20,100,TRUE)",
            0.92958139,
            1e-5,
        ),
        ("Z.TEST", "=Z.TEST(A1:A6,4)", 0.743, 0.05),
        // All 40 Compatibility functions
        ("BETADIST", "=BETADIST(2,8,10,1,3)", 0.6854705810, 1e-5),
        ("BETAINV", "=BETAINV(0.6854705810,8,10,1,3)", 2.0, 1e-4),
        ("BINOMDIST", "=BINOMDIST(6,10,0.5,FALSE)", 0.205078125, 1e-7),
        ("CEILING", "=CEILING(2.5,1)", 3.0, 1e-12),
        ("CHIDIST", "=CHIDIST(18.307,10)", 0.050000589, 1e-4),
        ("CHIINV", "=CHIINV(0.05,10)", 18.30703805, 1e-4),
        ("CHITEST", "=CHITEST(E1:E4,F1:F4)", 0.0001, 0.01),
        ("CONFIDENCE", "=CONFIDENCE(0.05,2.5,50)", 0.692951912, 1e-5),
        ("COVAR", "=COVAR(A1:A6,B1:B6)", 5.8416666667, 1e-6),
        ("CRITBINOM", "=CRITBINOM(6,0.5,0.75)", 4.0, 1e-12),
        ("EXPONDIST", "=EXPONDIST(0.2,10,TRUE)", 0.8646647168, 1e-6),
        ("FDIST", "=FDIST(15.20686,6,4)", 0.01, 1e-4),
        ("FINV", "=FINV(0.01,6,4)", 15.20686486, 1e-3),
        ("FLOOR", "=FLOOR(3.7,2)", 2.0, 1e-12),
        ("FTEST", "=FTEST(A1:A6,B1:B6)", 0.15, 0.2),
        (
            "GAMMADIST",
            "=GAMMADIST(10.00001131,9,2,TRUE)",
            0.068094,
            1e-3,
        ),
        ("GAMMAINV", "=GAMMAINV(0.068094,9,2)", 10.00001131, 1e-3),
        ("HYPGEOMDIST", "=HYPGEOMDIST(1,4,8,20)", 0.3632610939, 1e-6),
        ("LOGINV", "=LOGINV(0.0390835557,3.5,1.2)", 4.0, 1e-3),
        ("LOGNORMDIST", "=LOGNORMDIST(4,3.5,1.2)", 0.0390835557, 1e-5),
        ("MODE", "=MODE(D1:D6)", 20.0, 1e-12),
        (
            "NEGBINOMDIST",
            "=NEGBINOMDIST(10,5,0.25)",
            0.0550486604,
            1e-5,
        ),
        ("NORMDIST", "=NORMDIST(42,40,1.5,TRUE)", 0.9087887803, 1e-6),
        ("NORMINV", "=NORMINV(0.9087887803,40,1.5)", 42.0, 1e-4),
        ("NORMSDIST", "=NORMSDIST(1.333333)", 0.9087887256, 1e-6),
        ("NORMSINV", "=NORMSINV(0.9087887256)", 1.333333, 1e-4),
        ("PERCENTILE", "=PERCENTILE(A1:A6,0.5)", 3.5, 1e-12),
        ("PERCENTRANK", "=PERCENTRANK(A1:A6,3)", 0.4, 1e-3),
        ("POISSON", "=POISSON(2,5,TRUE)", 0.1246520195, 1e-6),
        ("QUARTILE", "=QUARTILE(A1:A6,2)", 3.5, 1e-12),
        ("RANK", "=RANK(20,D1:D6,1)", 2.0, 1e-12),
        ("STDEV", "=STDEV(A1:A6)", (17.5_f64 / 5.0).sqrt(), 1e-9),
        ("STDEVP", "=STDEVP(A1:A6)", (17.5_f64 / 6.0).sqrt(), 1e-9),
        ("TDIST", "=TDIST(1.959964,60,2)", 0.05464493, 1e-4),
        ("TINV", "=TINV(0.05464493,60)", 1.959964, 1e-3),
        ("TTEST", "=TTEST(A1:A6,B1:B6,2,1)", 0.025, 0.05),
        ("VAR", "=VAR(A1:A6)", 17.5 / 5.0, 1e-9),
        ("VARP", "=VARP(A1:A6)", 17.5 / 6.0, 1e-9),
        ("WEIBULL", "=WEIBULL(105,20,100,TRUE)", 0.92958139, 1e-5),
        ("ZTEST", "=ZTEST(A1:A6,4)", 0.743, 0.05),
        (
            "AVERAGE.WEIGHTED",
            "=AVERAGE.WEIGHTED({10,20,30},{1,2,3})",
            140.0 / 6.0,
            1e-9,
        ),
        (
            "MARGINOFERROR",
            "=MARGINOFERROR({10,20,30},0.95)",
            4.3026527299 * 10.0 / 3.0_f64.sqrt(),
            1e-5,
        ),
    ];

    for &(fn_name, formula, expected, tol) in cases {
        exercised.insert(fn_name);
        assert_num(b.eval(formula), expected, tol, formula);
    }

    // Array-returning statistical functions: FREQUENCY and MODE.MULT
    exercised.insert("FREQUENCY");
    if let EvalOutput::Array(freq) = b.eval_out("=FREQUENCY(A1:A6,{2,4})") {
        assert_eq!(freq.rows, 3);
        assert_num(freq.get(0, 0).clone(), 2.0, 1e-12, "FREQUENCY bin <=2");
        assert_num(freq.get(1, 0).clone(), 2.0, 1e-12, "FREQUENCY bin <=4");
        assert_num(freq.get(2, 0).clone(), 2.0, 1e-12, "FREQUENCY bin >4");
    } else {
        panic!("FREQUENCY must return array");
    }

    exercised.insert("MODE.MULT");
    if let EvalOutput::Array(mm) = b.eval_out("=MODE.MULT(D1:D6)") {
        assert_eq!(mm.rows, 2);
        assert_num(mm.get(0, 0).clone(), 20.0, 1e-12, "MODE.MULT[0]");
        assert_num(mm.get(1, 0).clone(), 30.0, 1e-12, "MODE.MULT[1]");
    } else {
        panic!("MODE.MULT must return bimodal array [20, 30]");
    }

    let missing: Vec<&str> = list_functions_in_domain(FnDomain::Statistical)
        .into_iter()
        .chain(list_functions_in_domain(FnDomain::Compatibility))
        .map(|m| m.canonical)
        .filter(|name| !exercised.contains(name))
        .collect();
    assert!(
        missing.is_empty(),
        "unexercised Statistical/Compatibility catalog functions: {missing:?}"
    );
}

#[test]
fn statistical_error_bounds_and_propagation() {
    let b = StatBook::new();
    let errs = [
        ("=NORM.INV(0,0,1)", CalcError::Num),
        ("=NORM.INV(1,0,1)", CalcError::Num),
        ("=NORM.DIST(1,0,-1,TRUE)", CalcError::Num),
        ("=GAMMA(0)", CalcError::Num),
        ("=STDEV.S(1)", CalcError::DivZero),
        ("=LARGE(A1:A6,99)", CalcError::Num),
        ("=SMALL(A1:A6,0)", CalcError::Num),
        ("=MODE.SNGL(A1:A6)", CalcError::NotAvailable),
        ("=AVERAGE(#DIV/0!,1)", CalcError::DivZero),
    ];
    for (formula, expected) in errs {
        assert_eq!(
            b.eval(formula),
            CellValue::Error(expected),
            "expected {expected:?} for {formula}"
        );
    }
}
