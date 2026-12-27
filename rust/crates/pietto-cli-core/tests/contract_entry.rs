//! `pietto contract draft --from` an Arrow or Parquet file: the native shell gets the files as
//! `ShellEnd::Contract`, reads their schemas in the runtime's crates and runs the command again
//! with them; the `pietto` bin, which has no such readers, refuses the file.

use pietto_cli_core::cli::{
    Chunk, ColumnSchema, FileSchema, Format, Shell, ShellEnd, on_command_stack, run_in_shell,
};
use pyvalue::PyStr;

fn shell(args: &[&str], schemas: Vec<FileSchema>) -> (ShellEnd, String) {
    let args: Vec<PyStr> = args.iter().map(|arg| PyStr::from(*arg)).collect();
    let shell = Shell {
        columns: 80,
        version: "0.0.0".to_owned(),
        python: pietto_argparse::Version(3, 13, 13),
        schemas,
        compared: None,
        input: None,
    };
    let (end, chunks) = on_command_stack(move || run_in_shell(&args, shell));
    let text = chunks
        .iter()
        .map(|chunk| match chunk {
            Chunk::Lineage(_) => unreachable!("contract writes no lineage"),
            Chunk::Text(bytes) | Chunk::Bytes(bytes, _) | Chunk::Stderr(bytes) => {
                String::from_utf8_lossy(bytes)
            }
        })
        .collect();
    (end, text)
}

#[test]
fn the_shell_reads_the_schema_and_runs_the_command_again() {
    let root = std::env::temp_dir().join(format!("pietto-contract-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("a directory");
    let write = |name: &str, data: &[u8]| {
        let path = root.join(name);
        std::fs::write(&path, data).expect("a file");
        path.to_str().expect("UTF-8").to_owned()
    };
    write(
        "pietto.toml",
        b"schema_version = 2\n\n[sources]\ninclude = [\"*.pietto\"]\n",
    );
    write("main.pietto", b"shape Unused:\n    a: Int\n");
    let (arrow, parquet) = (
        write("a.arrow", b"ARROW1\0\0"),
        write("p.parquet", b"PAR1    "),
    );
    let project = root.to_str().expect("UTF-8").to_owned();
    let args = |dialect: &'static str| {
        let mut args = vec![
            "contract",
            "draft",
            "--project",
            &project,
            "--dialect",
            dialect,
        ];
        args.extend([
            "--from",
            &arrow,
            "--from",
            &parquet,
            "--module",
            "new.pietto",
        ]);
        args.extend(["--emission-contract", "contract.json"]);
        args.into_iter().map(str::to_owned).collect::<Vec<_>>()
    };
    let run = |dialect, schemas| {
        let args = args(dialect);
        shell(
            &args.iter().map(String::as_str).collect::<Vec<_>>(),
            schemas,
        )
    };

    let asked = vec![
        (arrow.clone(), Format::Arrow),
        (parquet.clone(), Format::Parquet),
    ];
    assert_eq!(
        run("duckdb", Vec::new()),
        (ShellEnd::Contract(asked), String::new())
    );

    let column = |name: &str| ColumnSchema {
        name: name.to_owned(),
        duckdb_type: "BIGINT".to_owned(),
        nullable: true,
    };
    let (read, refused) = (Ok(vec![column("n")]), Err("The file is cut.".to_owned()));
    let schemas = |second| {
        vec![
            FileSchema {
                path: arrow.clone(),
                columns: Ok(vec![column("id")]),
            },
            FileSchema {
                path: parquet.clone(),
                columns: second,
            },
        ]
    };
    let (end, text) = run("duckdb", schemas(read));
    assert_eq!(end, ShellEnd::Exit(0), "{text}");
    assert!(text.contains("shape A:\\n    id: Int | None\\n"), "{text}");
    let (end, text) = run("duckdb", schemas(refused));
    assert_eq!(end, ShellEnd::Exit(2));
    assert!(text.contains("\"message\": \"The file is cut.\""), "{text}");
    // Another target reads no such file, so nothing asks the shell for it.
    let (end, text) = run("postgres", Vec::new());
    assert_eq!(end, ShellEnd::Exit(2));
    assert!(text.contains("drafts a contract for duckdb"), "{text}");

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_pietto"))
        .args(args("duckdb"))
        .output()
        .expect("pietto runs");
    assert_eq!(out.status.code(), Some(2));
    let text = String::from_utf8(out.stdout).expect("UTF-8");
    assert!(
        text.contains("needs the pietto package's native shell"),
        "{text}"
    );
    std::fs::remove_dir_all(&root).expect("removed");
}
