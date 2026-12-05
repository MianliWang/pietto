//! The pure Project IR tables (operator slot laws, analysis invalidation) against the oracle's
//! `json.dumps(..., sort_keys=True)` dump (`stage2/prep/pcore3/ir_tables_dump.py`).
use pietto_project_core::_project::project_ir_operators::{
    ProjectIRLogicalOperatorKind as K, project_ir_established_property_slots,
    project_ir_preserved_property_slots,
};
use pietto_project_core::_project::project_ir_verification::{
    ProjectIRChangeDomain as D, assess_project_ir_analysis_invalidation,
};

fn list<'a>(items: impl IntoIterator<Item = &'a str>) -> String {
    let quoted: Vec<String> = items
        .into_iter()
        .map(|item| format!("\"{item}\""))
        .collect();
    format!("[{}]", quoted.join(", "))
}

fn combinations(n: usize, k: usize) -> Vec<Vec<usize>> {
    if k == 0 {
        return vec![vec![]];
    }
    (0..n)
        .flat_map(|first| {
            combinations(n - first - 1, k - 1)
                .into_iter()
                .map(move |rest| {
                    std::iter::once(first)
                        .chain(rest.into_iter().map(|i| i + first + 1))
                        .collect()
                })
        })
        .collect()
}

#[test]
fn ir_tables_match_the_oracle() {
    let mut invalidation = Vec::new();
    for k in 1..=3 {
        for combo in combinations(D::ALL.len(), k) {
            let domains: Vec<D> = combo.iter().map(|i| D::ALL[*i]).collect();
            let result = assess_project_ir_analysis_invalidation(&domains);
            invalidation.push(format!(
                "[{}, {}, {}]",
                list(domains.iter().map(|d| d.value())),
                list(result.invalidated.iter().map(|k| k.value())),
                list(result.preserved.iter().map(|k| k.value())),
            ));
        }
    }
    let mut kinds: Vec<K> = K::ALL.to_vec();
    kinds.sort_by_key(|kind| kind.value());
    let slots: Vec<String> = kinds
        .iter()
        .map(|kind| {
            format!(
                "\"{}\": [{}, {}]",
                kind.value(),
                list(
                    project_ir_preserved_property_slots(*kind)
                        .iter()
                        .map(|s| s.value())
                ),
                list(
                    project_ir_established_property_slots(*kind)
                        .iter()
                        .map(|s| s.value())
                ),
            )
        })
        .collect();
    let actual = format!(
        "{{\"invalidation\": [{}], \"slots\": {{{}}}}}\n",
        invalidation.join(", "),
        slots.join(", ")
    );
    let expected = include_str!("data_ir_tables.json");
    assert_eq!(actual, expected);
}
