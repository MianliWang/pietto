//! Compare the public cache process with fresh batch compilation after every edit.
#![forbid(unsafe_code)]

use pietto_review::run;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

struct Project {
    dir: PathBuf,
    cache: PathBuf,
    dialect: &'static str,
}

impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(self.dir.parent().unwrap()).unwrap();
    }
}

impl Project {
    fn new(test: &str, dialect: &'static str) -> Self {
        let name = format!("pietto-cache-{}-{test}-{dialect}", std::process::id());
        let root = std::env::temp_dir().canonicalize().unwrap().join(name);
        fs::create_dir(&root).unwrap();
        let dir = root.join("project");
        fs::create_dir(&dir).unwrap();
        let example = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/projects")
            .join(dialect);
        for file in ["pietto.toml", "main.pietto", "contract.json"] {
            fs::copy(example.join(file), dir.join(file)).unwrap();
        }
        Self {
            dir,
            cache: root.join("cache"),
            dialect,
        }
    }

    fn args(&self) -> [&str; 6] {
        [
            "--project",
            self.dir.to_str().unwrap(),
            "--dialect",
            self.dialect,
            "--emission-contract",
            "contract.json",
        ]
    }

    fn oracle(&self, options: &[&str]) -> (i64, Vec<u8>) {
        let mut args = vec!["emit-sql", "--all", "--format", "json"];
        args.extend(self.args());
        args.extend_from_slice(options);
        let (exit, bytes, err) = run(&args);
        assert!(err.is_empty());
        assert!(bytes.ends_with(b"\n"));
        (exit, bytes)
    }

    fn command(&self, disk: bool) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_pietto-cache"));
        cmd.args(self.args());
        if disk {
            cmd.arg("--cache-dir").arg(&self.cache);
        }
        cmd
    }

    fn once(&self, options: &[&str], state: &str) {
        let compiler: Vec<_> = options
            .iter()
            .copied()
            .filter(|s| *s != "--explain-cache")
            .collect();
        let (exit, bytes) = self.oracle(&compiler);
        let got = self
            .command(!state.starts_with("cold"))
            .args(options)
            .output()
            .unwrap();
        assert_eq!(got.status.code().map(i64::from), Some(exit));
        assert!(got.stdout == bytes, "{} {options:?} {state}", self.dialect);
        check_state(exit, &String::from_utf8(got.stderr).unwrap(), state);
    }
}

fn check_state(exit: i64, observed: &str, expected: &str) {
    if expected == "error" {
        assert_ne!(exit, 0);
        assert!(
            matches!(observed, "miss\n" | "bypass\n" | "cold\n"),
            "{observed:?}"
        );
    } else {
        assert_eq!(exit, 0);
        assert_eq!(observed, format!("{expected}\n"));
    }
}

#[test]
fn all_targets_match_fresh_json_across_processes() {
    for dialect in ["postgres", "mysql", "duckdb", "sqlite"] {
        let p = Project::new("batch", dialect);
        p.once(&[], "cold");
        assert!(!p.cache.exists());
        p.once(&[], "miss");
        p.once(&[], "disk");
        // The DuckDB example has no data rule.
        if dialect != "duckdb" {
            p.once(&["--kind", "check"], "miss");
            p.once(&["--kind", "check"], "disk");
        }
    }
}

#[test]
fn unavailable_output_is_a_failure() {
    let p = Project::new("full", "duckdb");
    let full = || fs::File::options().write(true).open("/dev/full").unwrap();
    for (out, err) in [
        (full().into(), Stdio::piped()),
        (Stdio::piped(), full().into()),
    ] {
        let got = p.command(false).stdout(out).stderr(err).output().unwrap();
        assert_eq!(got.status.code(), Some(2), "{got:?}");
    }
}

#[test]
fn explanation_is_optional_and_never_opens_a_store_on_its_own() {
    let p = Project::new("no-store", "postgres");
    let flag = "--explain-cache";
    p.once(&[flag], "cold inputs=1 change=first reason=no_store");
    let bad = p.command(true).args([flag, flag]).output().unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(bad.stdout.is_empty());
    assert!(!p.cache.exists());
    let mut child = p
        .command(false)
        .arg("--session")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"compile\ncompile\n")
        .unwrap();
    let got = child.wait_with_output().unwrap();
    assert!(got.status.success());
    assert_eq!(got.stdout, p.oracle(&[]).1.repeat(2));
    assert_eq!(got.stderr, b"cold\nmemory\n");
}

#[test]
fn selection_and_sql_options_replace_the_previous_entry() {
    let p = Project::new("options", "postgres");
    let path = p.dir.join("main.pietto");
    let source = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        source.replace("    group by", "    where qty >= 2\n    group by"),
    )
    .unwrap();
    p.once(&[], "miss");
    let mut flags = [
        "--module",
        "main.pietto",
        "--kind",
        "query",
        "--name",
        "order_totals",
        "--literal-policy",
        "bind-safe",
        "--rewrite-rules",
        "v1",
    ];
    for end in [2, 4, 6, 8, 10] {
        p.once(&flags[..end], "miss");
        p.once(&flags[..end], "disk");
    }
    flags[9] = "off";
    p.once(&flags, "miss");
    flags[7] = "preserve";
    p.once(&flags, "miss");
    p.once(&flags, "disk");
    p.once(&[], "miss");
    let file = p.cache.join("batch.v1");
    let before = fs::read(&file).unwrap();
    for _ in 0..2 {
        p.once(&["--name", "missing"], "error");
    }
    assert_eq!(fs::read(file).unwrap(), before);
}

#[test]
fn a_constant_keeps_its_source_value_and_an_edit_misses() {
    let p = Project::new("constant", "postgres");
    let path = p.dir.join("main.pietto");
    let source = fs::read_to_string(&path).unwrap();
    let edited = source.replace("    group by", "    where qty >= least\n    group by");
    assert_ne!(source, edited);
    for value in [2, 3] {
        fs::write(&path, format!("least: Int = {value}\n\n{edited}")).unwrap();
        p.once(&[], "miss");
        p.once(&[], "disk");
    }
    let set = p.command(true).args(["--set", "least=4"]).output().unwrap();
    assert_eq!(set.status.code(), Some(2));
    assert!(set.stdout.is_empty());
}

#[test]
fn a_filtered_disk_batch_depends_on_the_whole_selected_input() {
    let p = Project::new("selected", "postgres");
    let main = p.dir.join("main.pietto");
    let source = fs::read_to_string(&main).unwrap() + "\nexport query order_totals\n";
    fs::write(&main, &source).unwrap();
    fs::write(
        p.dir.join("mid.pietto"),
        "from \"main.pietto\" import query order_totals\nexport query totals\n\nquery totals:\n    from order_totals\n    select order_id, total_cents\n",
    ).unwrap();
    fs::write(
        p.dir.join("report.pietto"),
        "from \"mid.pietto\" import query totals\n\nquery report:\n    from totals\n    select order_id, total_cents\n",
    ).unwrap();
    let options = [
        "--module",
        "report.pietto",
        "--kind",
        "query",
        "--name",
        "report",
    ];
    p.once(&options, "miss");
    let mut explained = options.to_vec();
    explained.push("--explain-cache");
    p.once(
        &explained,
        "disk inputs=3 change=first reason=verified_entry",
    );
    // A same-length edit two imports away changes the emitted SQL.
    fs::write(&main, source.replace("qty *", "qty +")).unwrap();
    p.once(&options, "miss");
    p.once(&options, "disk");
    // An unrelated module changes the source receipts of the selected query.
    let other = p.dir.join("other.pietto");
    fs::write(&other, "shape Other:\n    id: Int\n").unwrap();
    p.once(&options, "miss");
    fs::write(&other, "shape Other:\n    ix: Int\n").unwrap();
    p.once(
        &explained,
        "miss inputs=4 change=first reason=no_matching_entry",
    );
    fs::write(&main, source.replace("total_cents", "price_cents")).unwrap();
    p.once(&options, "error");
    fs::write(&main, source.replace("qty *", "qty +")).unwrap();
    p.once(&options, "disk");
}

#[test]
fn session_rereads_files_and_keeps_failures_out_of_memory() {
    let p = Project::new("session", "postgres");
    let mut child = p
        .command(true)
        .args(["--session", "--explain-cache"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let mut step = |expected: &str| {
        let (exit, bytes) = p.oracle(&[]);
        writeln!(child.stdin.as_mut().unwrap(), "compile").unwrap();
        let mut line = Vec::new();
        stdout.read_until(b'\n', &mut line).unwrap();
        assert!(line == bytes, "session output differs at {expected}");
        let mut state = String::new();
        stderr.read_line(&mut state).unwrap();
        let (status, detail) = state.trim_end().split_once(' ').unwrap();
        check_state(exit, &format!("{status}\n"), expected);
        detail.to_owned()
    };
    assert_eq!(
        step("miss"),
        "inputs=1 change=first reason=no_matching_entry"
    );
    assert_eq!(step("memory"), "inputs=1 change=none reason=last_success");
    let main = p.dir.join("main.pietto");
    let source = fs::read_to_string(&main).unwrap();
    fs::write(&main, format!("\n{source}")).unwrap();
    assert_eq!(
        step("miss"),
        "inputs=1 change=sources reason=no_matching_entry"
    );
    let duplicate = p.dir.join("copy.pietto");
    fs::write(&duplicate, &source).unwrap();
    step("error");
    let config = p.dir.join("pietto.toml");
    let original_config = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        format!("{original_config}\nexclude = [\"copy.pietto\"]\n"),
    )
    .unwrap();
    step("memory");
    fs::write(config, original_config).unwrap();
    step("error");
    fs::remove_file(duplicate).unwrap();
    fs::remove_file(&main).unwrap();
    assert_eq!(
        step("error"),
        "inputs=unknown change=unknown reason=preparation_failed"
    );
    fs::write(&main, "query broken:\n    from absent\n    select id\n").unwrap();
    step("error");
    step("error");
    fs::write(&main, source.replace("order_totals", "fixed")).unwrap();
    step("miss");
    // The untouched importer must see every edit in its dependency. Adding
    // another module before both changes their offsets in the project arena.
    let exported = format!("{source}\nexport query order_totals\n");
    fs::write(&main, &exported).unwrap();
    fs::write(
        p.dir.join("report.pietto"),
        "from \"main.pietto\" import query order_totals\n\nquery report:\n    from order_totals\n    select order_id, total_cents\n",
    )
    .unwrap();
    step("miss");
    let before = p.dir.join("a.pietto");
    fs::write(&before, "shape Other:\n    id: Int\n").unwrap();
    step("miss");
    fs::write(&main, exported.replace("qty *", "qty +")).unwrap();
    step("miss");
    fs::write(&main, exported.replace("total_cents", "price_cents")).unwrap();
    step("error");
    fs::write(&main, exported.replace("group by", "group !!")).unwrap();
    step("error");
    fs::remove_file(&before).unwrap();
    fs::write(&main, &exported).unwrap();
    step("miss");
    step("memory");
    let contract = p.dir.join("contract.json");
    let original = fs::read_to_string(&contract).unwrap();
    fs::write(&contract, "{}").unwrap();
    step("error");
    fs::write(contract, format!("\n{original}")).unwrap();
    assert_eq!(
        step("miss"),
        "inputs=2 change=contract reason=no_matching_entry"
    );
    let replacement = p.dir.join("replacement.tmp");
    fs::write(&replacement, &exported).unwrap();
    fs::rename(replacement, &main).unwrap();
    assert_eq!(
        step("miss"),
        "inputs=2 change=physical reason=no_matching_entry"
    );
    // Replace only the root. The selected files keep their paths, bytes and inodes.
    let moved = p.dir.with_file_name("previous");
    fs::rename(&p.dir, &moved).unwrap();
    fs::create_dir(&p.dir).unwrap();
    for file in [
        "pietto.toml",
        "main.pietto",
        "report.pietto",
        "contract.json",
    ] {
        fs::rename(moved.join(file), p.dir.join(file)).unwrap();
    }
    assert_eq!(
        step("miss"),
        "inputs=2 change=root reason=no_matching_entry"
    );
    step("memory");
    assert!(child.wait().unwrap().success());
    p.once(&[], "disk");
}

#[test]
fn damaged_entries_and_nonprivate_directories_never_supply_results() {
    let p = Project::new("damage", "postgres");
    let file = p.cache.join("batch.v1");
    p.once(&[], "miss");
    let mut bytes = fs::read(&file).unwrap();
    let middle = bytes.len() / 2;
    fs::write(&file, &bytes[..middle]).unwrap();
    p.once(&[], "miss");
    p.once(&[], "disk");
    bytes[middle] ^= 1;
    fs::write(&file, &bytes).unwrap();
    p.once(&[], "miss");
    p.once(&[], "disk");
    fs::set_permissions(&p.cache, fs::Permissions::from_mode(0o755)).unwrap();
    p.once(&[], "bypass");
    let before = fs::read(&file).unwrap();
    let main = p.dir.join("main.pietto");
    fs::write(&main, format!("\n{}", fs::read_to_string(&main).unwrap())).unwrap();
    p.once(&[], "bypass");
    assert_eq!(fs::read(file).unwrap(), before);
}

#[test]
fn only_a_success_can_initialize_an_empty_destination() {
    let p = Project::new("foreign", "postgres");
    use std::os::unix::ffi::OsStrExt;
    let bad = p
        .command(true)
        .arg("--name")
        .arg(std::ffi::OsStr::from_bytes(&[0xff]))
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(bad.stdout.is_empty());
    p.once(&["--name", "missing"], "error");
    assert!(!p.cache.exists());
    fs::create_dir(&p.cache).unwrap();
    fs::set_permissions(&p.cache, fs::Permissions::from_mode(0o700)).unwrap();
    let names = ["key.v1", "pending.v1", "batch.v1"];
    for file in names {
        let f = p.cache.join(file);
        fs::write(&f, [7; 32]).unwrap();
        fs::set_permissions(f, fs::Permissions::from_mode(0o600)).unwrap();
    }
    p.once(&[], "bypass");
    for file in names {
        assert_eq!(fs::read(p.cache.join(file)).unwrap(), [7; 32]);
    }
    let mut in_tree = Project::new("inside", "postgres");
    in_tree.cache = in_tree.dir.join("cache");
    in_tree.once(&[], "bypass");
    assert!(!in_tree.cache.exists());
}

#[test]
fn busy_and_interrupted_writers_leave_valid_results() {
    let p = Project::new("writers", "postgres");
    p.once(&[], "miss");
    let lock = fs::File::open(&p.cache).unwrap();
    lock.lock().unwrap();
    p.once(
        &["--explain-cache"],
        "bypass inputs=1 change=first reason=store_unavailable",
    );
    lock.unlock().unwrap();
    p.once(&[], "disk");
    let pending = p.cache.join("pending.v1");
    fs::write(&pending, b"partial").unwrap();
    fs::set_permissions(&pending, fs::Permissions::from_mode(0o600)).unwrap();
    let contract = p.dir.join("contract.json");
    let text = fs::read_to_string(&contract).unwrap();
    let edited = text.replace("\"column\": \"qty\"", "\"column\": \"pcs\"");
    assert_ne!(text, edited);
    assert_eq!(text.len(), edited.len());
    fs::write(&contract, edited).unwrap();
    p.once(&[], "miss");
    assert!(!pending.exists());
    p.once(&[], "disk");
    fs::write(contract, text).unwrap();
    p.once(&[], "miss");
}
