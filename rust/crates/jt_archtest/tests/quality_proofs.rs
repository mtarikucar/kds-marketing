//! A module's "met" names what shows it (`usecases::quality`); when that is gone, so is the answer.

use jt_archtest::workspace_dir;

#[test]
fn every_met_answer_names_a_test_or_a_heading_that_is_there() {
    let root = workspace_dir().join("..");
    let there = |proof: &str| {
        let (path, what) = proof.split_once('#')?;
        let text = std::fs::read_to_string(root.join(path)).ok()?;
        text.contains(what).then_some(())
    };
    let gone: Vec<_> = jt_app::usecases::quality::proofs()
        .filter(|(_, proof)| there(proof).is_none())
        .collect();
    assert!(gone.is_empty(), "no such proof: {gone:?}");
}
