//! The stack of a call in a process whose address space has a limit, which Linux enforces.
#![cfg(target_os = "linux")]

use std::thread::current;

use pyvalue::threading::{on_stack, stack_in_room};
use rustix::process::{Resource, Rlimit, setrlimit};

const CASE: &str = "PYVALUE_TEST_ADDRESS_SPACE";
const STACK: usize = 512 << 20;

/// A case is how many MiB more the process can map, and the stack in MiB that a wish for 512 gets.
#[test]
fn a_stack_leaves_most_of_a_limited_room_to_the_heap() {
    let Ok(case) = std::env::var(CASE) else {
        // The limit holds for a whole process, so each case has its own.
        for case in ["400 None", "560 Some(64)", "800 Some(128)", "1600 Some(256)", "3200 Some(512)"] {
            let done = std::process::Command::new(std::env::current_exe().expect("test binary"))
                .env(CASE, case)
                .args(["--exact", "--nocapture", "threading::a_stack_leaves_most_of_a_limited_room_to_the_heap"])
                .output()
                .expect("a child process");
            assert!(String::from_utf8_lossy(&done.stdout).contains("1 passed"), "{case}: {done:?}");
        }
        return;
    };
    let (room, expected) = case.split_once(' ').expect("a case");
    let status = std::fs::read_to_string("/proc/self/status").expect("status");
    let size = status.split_once("VmSize:").and_then(|(_, size)| size.split_whitespace().next()).expect("VmSize");
    let limit = Some((size.parse::<u64>().expect("KiB") << 10) + (room.parse::<u64>().expect("MiB") << 20));
    setrlimit(Resource::As, Rlimit { current: limit, maximum: limit }).expect("a limit");
    let stack = stack_in_room(STACK);
    assert_eq!(format!("{:?}", stack.map(|stack| stack >> 20)), expected);
    // Wherever the call runs, it has a heap.
    let boxes = || (0..40_000_u32).map(Box::new).collect::<Vec<_>>().len();
    let here = current().id();
    let (there, boxes) = on_stack(STACK, || (current().id(), boxes()));
    assert_eq!((there != here, boxes), (stack.is_some(), 40_000));
}
