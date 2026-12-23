//! 聴感テストの固定の軌跡（`fixtures/listening/`、Issue #59）が、入力の長さで使えること。

use std::path::Path;

use trajectory::Trajectory;

#[test]
fn every_listening_trajectory_is_valid_for_its_input() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/listening");
    let patterns = [
        ("front", 4),
        ("back", 4),
        ("left", 4),
        ("right", 4),
        ("up", 4),
        ("down", 4),
        ("pass-left-front-right", 4),
        ("cross-back", 4),
        ("orbit-8s", 8),
        ("recede", 4),
    ];
    for (name, seconds) in patterns {
        let json = std::fs::read_to_string(dir.join(format!("{name}.json"))).expect(name);
        let trajectory = Trajectory::parse(&json).expect(name);
        trajectory.ensure_within(seconds * 48_000).expect(name);
    }
    let files = std::fs::read_dir(&dir)
        .expect("読める")
        .filter(|entry| {
            let path = entry.as_ref().expect("entry").path();
            path.extension().is_some_and(|e| e == "json")
        })
        .count();
    assert_eq!(files, patterns.len(), "一覧にない軌跡がない");
}
