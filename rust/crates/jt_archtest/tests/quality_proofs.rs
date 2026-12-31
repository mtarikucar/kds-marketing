//! A module's "met" names what shows it (`usecases::quality`); when that is gone, so is the answer.

use jt_archtest::workspace_dir;

#[test]
fn every_met_answer_names_a_file_that_is_there() {
    let root = workspace_dir().join("..");
    let gone: Vec<_> = jt_app::usecases::quality::proofs()
        .filter(|(_, path)| !root.join(path).is_file())
        .collect();
    assert!(gone.is_empty(), "no such proof: {gone:?}");
}
