//! The deepest job-store input a native seam reads, on the command stack as the `pietto` bin and
//! the native extension run it (blueprint 3.5; moved from pietto-cli-core's `tests/depth.rs`, so
//! the compile crates' dev graph stays out of the runtime crates).
#![cfg(unix)] // the job store imports fcntl

use pietto_cli_core::cli::on_command_stack;
use pietto_jobs::_project::project_job_chunks::{MAGIC, decode_chunk};

/// The deepest job-store input a native seam reads (lead ruling R-W9-44): a chunk descriptor
/// (up to 2 MiB) nested to json's bound, 9998 arrays, which the oracle refuses CHUNK_FORMAT.
/// Dropping the parsed value recurses past a 1 MiB stack in a debug build; on the command
/// stack, as the saved and workspace seams run, a 1 MiB caller gets the refusal.
#[test]
fn a_chunk_descriptor_at_the_json_bound_is_refused_for_a_1_mib_caller() {
    let descriptor = format!("{}{}", "[".repeat(9998), "]".repeat(9998)).into_bytes();
    let mut data = MAGIC.to_vec();
    data.extend_from_slice(&(descriptor.len() as u64).to_be_bytes());
    data.extend_from_slice(&0u64.to_be_bytes()); // no frame
    data.extend_from_slice(&pyvalue::hashlib::sha256_digest(&descriptor));
    data.extend_from_slice(&descriptor);
    let refused = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || on_command_stack(|| decode_chunk(&data).err().map(|e| format!("{e:?}"))))
        .expect("a 1 MiB thread")
        .join()
        .expect("no panic");
    assert_eq!(
        refused.as_deref(),
        Some(r#"Store(JobStoreError("CHUNK_FORMAT"))"#)
    );
}
