//! Every table with a workspace's rows says whose it is and what may happen to its rows
//! (`jt_app::usecases::records::TABLES`), so none is left out of what a business can take away.

use std::collections::BTreeSet;

use jt_app::usecases::{modules, records::TABLES};

#[test]
fn every_table_says_whose_it_is() {
    let said: BTreeSet<&str> = TABLES.iter().map(|t| t.name).collect();
    assert_eq!(said.len(), TABLES.len(), "a table is said twice");
    let real = jt_archtest::tenant_tables();
    // Created by 0008, gone since 0033.
    let dropped = ["commission_default", "commission_user_rates", "commissions"];
    let real: BTreeSet<&str> = real
        .iter()
        .map(String::as_str)
        .filter(|t| !dropped.contains(t))
        .collect();
    let missing: Vec<_> = real.difference(&said).collect();
    let gone: Vec<_> = said.difference(&real).collect();
    assert!(
        missing.is_empty() && gone.is_empty(),
        "say in `records::TABLES` which module these belong to: {missing:?}; not there: {gone:?}"
    );
    let builtin: BTreeSet<String> = modules::catalog().into_iter().map(|b| b.id).collect();
    for module in TABLES.iter().filter_map(|t| t.module) {
        assert!(builtin.contains(module), "{module} is no module");
    }
    for module in &builtin {
        let has = TABLES.iter().any(|t| t.module == Some(module));
        assert!(has, "{module} has no table");
    }
}
