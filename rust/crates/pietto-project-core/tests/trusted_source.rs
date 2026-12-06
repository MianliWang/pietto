//! `_project/trusted_source.py` against the oracle: the scenarios and expected lines of
//! `tools/oracle-dumps/dump_trusted_source.py` (run on 191f0eed; the UnicodeDecodeError text is
//! not kept, its one caller maps it to a fixed message).
#![cfg(unix)] // the oracle fixtures are Linux layouts with symbolic links

use std::path::Path;
use std::sync::Arc;

use pietto_project_base::_project::path_trust::{
    _lstat_state, _pin_project_root, _stat_state, ProjectPinnedRoot,
};
use pietto_project_core::_project::model::ProjectInput;
use pietto_project_core::_project::module_carrier::ProjectModuleIdentity;
use pietto_project_core::_project::selected_input_index::ProjectSelectedInputEntry;
use pietto_project_core::_project::trusted_source::*;
use pietto_project_core::py::ProjectTrustedSourceSnapshotOrDiagnostic as Loaded;

fn entry(root: &ProjectPinnedRoot, name: &str) -> Arc<ProjectSelectedInputEntry> {
    let path = root.canonical_path.join(name);
    let leaf = _lstat_state(&path).expect("lstat");
    let link = path.is_symlink();
    Arc::new(ProjectSelectedInputEntry {
        identity: Arc::new(ProjectModuleIdentity::new(&name.into()).expect("a module path")),
        position: 0,
        project_input: Arc::new(ProjectInput {
            path: name.to_owned().into(),
            status: "parsed".to_owned(),
        }),
        canonical_path: path.canonicalize().expect("resolve"),
        logical_leaf_state: Arc::new(leaf),
        final_target_state: Arc::new(_stat_state(&path).expect("stat")),
        final_leaf_is_symlink: link,
        symlink_target: link
            .then(|| {
                std::fs::read_link(&path)
                    .expect("readlink")
                    .into_os_string()
            })
            .map(|target| pyvalue::os::fsdecode(&target)),
    })
}

fn outcome(
    root: &ProjectPinnedRoot,
    selected: &Arc<ProjectSelectedInputEntry>,
    limit: i64,
) -> String {
    match _load_trusted_source(root, selected, limit) {
        Ok(Loaded::ProjectTrustedSourceSnapshot(s)) => {
            s.__post_init__().expect("a valid snapshot");
            format!(
                "snapshot {} {} {} {}",
                s.path().as_str().unwrap(),
                s.position(),
                s.byte_count,
                s.sha256
            )
        }
        Ok(Loaded::Diagnostic(d)) => format!("diagnostic {}", d.repr()),
        Err(TrustedSourceLoadError::Trusted(e)) => {
            format!("trusted {} {}", e.reason.value(), e.reason.value())
        }
        Err(TrustedSourceLoadError::UnicodeDecode) => "UnicodeDecodeError".to_owned(),
        Err(TrustedSourceLoadError::Value(e)) => format!("{}: {}", e.kind.name(), e.message),
        Err(TrustedSourceLoadError::PathTrust(e)) => format!("path_trust {e:?}"),
    }
}

#[test]
fn trusted_source_scenarios() {
    let scratch = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pcore1-trusted-source");
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).expect("scratch");
    let write =
        |name: &str, bytes: &[u8]| std::fs::write(scratch.join(name), bytes).expect("write");
    write("ok.pietto", "abc\u{e9}\n".as_bytes());
    write("latin.pietto", b"caf\xe9\n");
    write("big.pietto", &vec![b'x'; 1_048_577]);
    write("edge.pietto", &vec![b'y'; 1_048_576]);
    write("changed.pietto", b"one\n");
    write("a.pietto", b"a\n");
    write("b.pietto", b"b\n");
    std::os::unix::fs::symlink("a.pietto", scratch.join("link.pietto")).expect("symlink");
    std::fs::create_dir(scratch.join("dir.pietto")).expect("mkdir");
    let root = _pin_project_root(&scratch).expect("pin");
    let limit = _PROJECT_SOURCE_UTF8_BYTES;
    let mut got = Vec::new();
    for name in [
        "ok.pietto",
        "latin.pietto",
        "big.pietto",
        "edge.pietto",
        "link.pietto",
    ] {
        got.push(format!(
            "{name} {}",
            outcome(&root, &entry(&root, name), limit)
        ));
    }
    got.push(format!(
        "limit {}",
        outcome(&root, &entry(&root, "ok.pietto"), 10)
    ));
    let changed = entry(&root, "changed.pietto");
    write("changed.pietto", b"three\n");
    got.push(format!("changed {}", outcome(&root, &changed, limit)));
    let link = entry(&root, "link.pietto");
    std::fs::remove_file(scratch.join("link.pietto")).expect("unlink");
    std::os::unix::fs::symlink("b.pietto", scratch.join("link.pietto")).expect("symlink");
    got.push(format!("relinked {}", outcome(&root, &link, limit)));
    got.push(format!(
        "dir.pietto {}",
        outcome(&root, &entry(&root, "dir.pietto"), limit)
    ));
    let overlay = ProjectOverlaySource {
        selected_input: entry(&root, "ok.pietto"),
        source_text: "z\u{e9}\u{1f600}".to_owned(),
    };
    got.push(format!(
        "overlay {} {} {} {}",
        overlay.byte_count(),
        overlay.sha256(),
        overlay.path().as_str().unwrap(),
        overlay.position()
    ));
    let error = require_trusted_sources(&[ProjectSource::ProjectOverlaySource(Arc::new(overlay))])
        .expect_err("an overlay is refused");
    got.push(format!("require {} {}", error.kind.name(), error.message));
    let expected = [
        "ok.pietto snapshot ok.pietto 0 6 b5c1b6ebc7f43a01175782538cc2081c19844b6e22a4ffa479aa21577bffe4c2",
        "latin.pietto UnicodeDecodeError",
        "big.pietto diagnostic Diagnostic(code='PIE-P1006', severity=<Severity.ERROR: 'error'>, message='Source exceeds the maximum supported size of 1048576 UTF-8 bytes.', location=SourceLocation(path='big.pietto', line=1, column=1, end_line=None, end_column=None), suggestion=None)",
        "edge.pietto snapshot edge.pietto 0 1048576 34bc6ad8178071438d388d4680bc6c236abeb0c88be1cee99a16f921d7d84999",
        "link.pietto snapshot link.pietto 0 2 87428fc522803d31065e7bce3cf03fe475096631e5e07bbd7a0fde60c4cf25c7",
        "limit ValueError: Trusted source byte limit must be exactly 1048576.",
        "changed trusted source_changed source_changed",
        "relinked trusted symbolic_link_changed symbolic_link_changed",
        "dir.pietto trusted source_changed source_changed",
        "overlay 7 81bf86541e21c9f7fad7493ab349938f16e84d820dc25d185451b77b7265a29e ok.pietto 0",
        "require TypeError Project sources must be trusted reads, not editor buffers.",
    ];
    assert_eq!(got, expected);
    let _ = std::fs::remove_dir_all(&scratch);
}
