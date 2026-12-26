#![forbid(unsafe_code)]

use xlsx6_formula::fn_registry::{lookup_fn_meta, OoxmlPrefixKind, EXCEL_FN_CATALOG};
use xlsx6_formula::{
    parse_formula, parse_localized_formula, parse_r1c1_formula, stringify_expr_ooxml_xlfn,
    stringify_formula_a1, stringify_formula_localized, stringify_formula_r1c1,
};
use xlsx6_grid::{CellAddr, GridLocaleId};

const ALL_SIX_LOCALES: [GridLocaleId; 6] = [
    GridLocaleId::EnUs,
    GridLocaleId::DeDe,
    GridLocaleId::FrFr,
    GridLocaleId::EsEs,
    GridLocaleId::KoKr,
    GridLocaleId::JaJp,
];

fn sample_formula_for_catalog_fn(canonical: &str, min_args: u16) -> String {
    match canonical {
        "LAMBDA" => "=LAMBDA(x,x+1)".to_owned(),
        "LET" => "=LET(x,A1,x+1)".to_owned(),
        "SINGLE" => "=@A1".to_owned(),
        _ => {
            let n = (min_args as usize).min(6);
            if n == 0 {
                format!("={canonical}()")
            } else {
                let args: Vec<String> = (1..=n).map(|i| format!("A{i}")).collect();
                format!("={canonical}({})", args.join(","))
            }
        }
    }
}

#[test]
fn all_508_catalog_functions_roundtrip_across_six_locales_and_xlfn() {
    assert_eq!(EXCEL_FN_CATALOG.len(), 514);

    for meta in &EXCEL_FN_CATALOG {
        assert_eq!(
            lookup_fn_meta(meta.canonical).map(|m| m.canonical),
            Some(meta.canonical),
            "catalog lookup failed for {}",
            meta.canonical
        );

        let en_src = sample_formula_for_catalog_fn(meta.canonical, meta.min_args);
        let ast = parse_formula(&en_src)
            .unwrap_or_else(|e| panic!("failed to parse canonical formula '{en_src}': {e:?}"));
        assert_eq!(
            stringify_formula_a1(&ast),
            en_src,
            "canonical A1 roundtrip mismatch for {}",
            meta.canonical
        );

        for loc in ALL_SIX_LOCALES {
            let loc_str = stringify_formula_localized(&ast, loc);
            let back_ast = parse_localized_formula(&loc_str, loc).unwrap_or_else(|e| {
                panic!(
                    "failed localized roundtrip for {} in {:?}: '{}' -> {:?}",
                    en_src, loc, loc_str, e
                )
            });
            assert_eq!(
                stringify_formula_a1(&back_ast),
                en_src,
                "localized roundtrip canonical mismatch for {} in {:?}: '{}'",
                meta.canonical,
                loc,
                loc_str
            );
        }

        let xlfn_out = stringify_expr_ooxml_xlfn(&ast);
        match meta.ooxml_prefix {
            OoxmlPrefixKind::None => assert!(
                !xlfn_out.starts_with("_xlfn."),
                "{} should not have _xlfn. prefix, got {}",
                meta.canonical,
                xlfn_out
            ),
            OoxmlPrefixKind::Xlfn => assert!(
                xlfn_out.starts_with("_xlfn."),
                "{} should have _xlfn. prefix, got {}",
                meta.canonical,
                xlfn_out
            ),
            OoxmlPrefixKind::XlfnXlws => assert!(
                xlfn_out.starts_with("_xlfn._xlws."),
                "{} should have _xlfn._xlws. prefix, got {}",
                meta.canonical,
                xlfn_out
            ),
        }
    }
}

#[test]
fn operator_precedence_structured_refs_arrays_and_xlpm_export() {
    let cases = [
        "=A1-(B1-C1)",
        "=A1/(B1/C1)",
        "=(A1+B1)*C1",
        "=A1^(B1^C1)",
        "=(10+5)%*2",
        "={1.5,2.5;3.5,4.5}",
        "=Table1[[#This Row],[Net]]*1.1",
        "=LAMBDA(x,y,x*y+1)(3,4)",
        "=LET(rate,0.05,amt,1000,amt*(1+rate))",
        "=IF(A1>=10,\"OK\",\"NO\")",
        "='Sales 2026'!$B$2:D10",
    ];

    for src in cases {
        let ast = parse_formula(src).unwrap_or_else(|e| panic!("parse failed for {src}: {e:?}"));
        assert_eq!(stringify_formula_a1(&ast), src);
        for loc in ALL_SIX_LOCALES {
            let loc_f = stringify_formula_localized(&ast, loc);
            let back = parse_localized_formula(&loc_f, loc)
                .unwrap_or_else(|e| panic!("locale {loc:?} failed for {src} -> {loc_f}: {e:?}"));
            assert_eq!(stringify_formula_a1(&back), src);
        }
    }

    let lam = parse_formula("=LAMBDA(x,y,x+y)(10,20)").unwrap();
    assert_eq!(
        stringify_expr_ooxml_xlfn(&lam),
        "_xlfn.LAMBDA(_xlpm.x,_xlpm.y,_xlpm.x+_xlpm.y)(10,20)"
    );
    let let_e = parse_formula("=LET(k,A1*2,k+5)").unwrap();
    assert_eq!(
        stringify_expr_ooxml_xlfn(&let_e),
        "_xlfn.LET(_xlpm.k,A1*2,_xlpm.k+5)"
    );

    let fr_mirr = parse_localized_formula("=TRIM(A1:A5;0,05;0,08)", GridLocaleId::FrFr).unwrap();
    assert_eq!(stringify_formula_a1(&fr_mirr), "=MIRR(A1:A5,0.05,0.08)");
    let fr_trim = parse_localized_formula("=SUPPRESPACE(A1)", GridLocaleId::FrFr).unwrap();
    assert_eq!(stringify_formula_a1(&fr_trim), "=TRIM(A1)");

    let de_sum = parse_localized_formula("=SUMME(A1:A5;1,25;WAHR)", GridLocaleId::DeDe).unwrap();
    assert_eq!(stringify_formula_a1(&de_sum), "=SUM(A1:A5,1.25,TRUE)");
    let es_if = parse_localized_formula("=SI(A1>0;VERDADERO;FALSO)", GridLocaleId::EsEs).unwrap();
    assert_eq!(stringify_formula_a1(&es_if), "=IF(A1>0,TRUE,FALSE)");
}

#[test]
fn r1c1_conversion_roundtrip_across_anchors_and_bases() {
    let bases = [
        CellAddr::new(1, 1).unwrap(),
        CellAddr::new(5, 4).unwrap(),
        CellAddr::new(20, 12).unwrap(),
    ];
    let formulas = [
        "=A1+B2",
        "=$A$1+$B2+C$3",
        "=SUM($A$1:D10)",
        "=INDEX(B2:E10,2,3)",
        "=IF(A1>0,B$2,$C3*2.5)",
        "=Sheet2!$A$1+Sheet2!C5",
    ];

    for base in bases {
        for src in formulas {
            let ast = parse_formula(src).unwrap();
            let r1c1 = stringify_formula_r1c1(&ast, base);
            let parsed_back = parse_r1c1_formula(&r1c1, base).unwrap_or_else(|e| {
                panic!("R1C1 roundtrip failed at {base:?} for {src} -> {r1c1}: {e:?}")
            });
            assert_eq!(
                stringify_formula_a1(&parsed_back),
                src,
                "R1C1 roundtrip mismatch at {base:?}: {src} -> {r1c1}"
            );
        }
    }

    let base = CellAddr::new(5, 4).unwrap(); // D5
    let rel = parse_formula("=B3+$A$1+$C5+E$2").unwrap();
    let r1c1 = stringify_formula_r1c1(&rel, base);
    assert_eq!(r1c1, "=R[-2]C[-2]+R1C1+RC3+R2C[1]");
    let back = parse_r1c1_formula(&r1c1, base).unwrap();
    assert_eq!(stringify_formula_a1(&back), "=B3+$A$1+$C5+E$2");
}
