//! A version of a module is a promise that it can be switched off (`usecases::releases`): code asks
//! about every version on the list, and about no other.

use std::collections::BTreeSet;
use std::path::Path;

use jt_app::usecases::{modules, releases::RELEASES};
use jt_archtest::workspace_dir;

/// Every `releases::on(r, modules::CONTENT, 2)`: the module's constant is its id in capitals.
fn asked(dir: &Path, found: &mut BTreeSet<(String, u32)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            asked(&path, found);
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        for call in text.split("releases::on(").skip(1) {
            let (_, named) = call.split_once("modules::").expect("a module's constant");
            let (module, version) = named.split_once(',').expect("a version");
            let digits: String = version
                .trim()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            found.insert((
                module.trim().to_lowercase(),
                digits.parse().expect("a number"),
            ));
        }
    }
}

#[test]
fn code_asks_about_every_version_and_about_no_other() {
    let mut found = BTreeSet::new();
    asked(&workspace_dir().join("crates/jt_app/src"), &mut found);
    let listed: BTreeSet<_> = RELEASES
        .iter()
        .filter(|r| r.settled.is_none())
        .map(|r| (r.module.to_owned(), r.version))
        .collect();
    assert_eq!(found, listed);
}

#[test]
fn each_modules_versions_follow_one_another_from_two() {
    for module in modules::catalog() {
        let of: Vec<u32> = RELEASES
            .iter()
            .filter(|r| r.module == module.id)
            .map(|r| r.version)
            .collect();
        let wanted: Vec<u32> = (2..).take(of.len()).collect();
        assert_eq!(of, wanted, "{}", module.id);
    }
    let known: BTreeSet<String> = modules::catalog().into_iter().map(|b| b.id).collect();
    assert!(RELEASES.iter().all(|r| known.contains(r.module)));
}

#[test]
fn the_way_back_stays_open_for_thirty_days() {
    let day = |s: &str| {
        let format = time::macros::format_description!("[year]-[month]-[day]");
        time::Date::parse(s, format).expect("YYYY-MM-DD")
    };
    for r in RELEASES {
        let out = day(r.day);
        if let Some(settled) = &r.settled {
            assert!((day(settled.day) - out).whole_days() >= 30, "{}", r.name);
        }
    }
}
