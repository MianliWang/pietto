//! `tests/test_execution_api_saved_read.py`: the stored batches a public R1 saved read of a
//! completed v7 capture hands out.

use pietto_execution::execution::_saved_read::{new_consumer_identity, open_saved_read};
use pietto_execution::py::{SavedBatchOrSavedReadEnd, Value};

use super::{
    NULL_FIRST_ROWS, case_reference, column, compiled, copied, forge, int, layout, op, s, saved,
    values,
};

/// tests/test_execution_api_saved_read.py::test_r1_hands_out_a_slice_over_its_member_s_buffers
///
/// A rebatched member goes out as its slice: the offset, the member's buffers and its bitmap,
/// even where the slice holds no NULL; so does a copy of the batch. Members joined into one
/// batch are copied together.
#[test]
fn test_r1_hands_out_a_slice_over_its_member_s_buffers() {
    let Some(case) = saved("r1-slice", NULL_FIRST_ROWS) else {
        return;
    };
    let first = vec![column(0, 0, None, &[2]), column(1, 0, Some("02"), &[0])];
    let second = vec![
        column(0, 1, None, &[2, 2]),
        column(0, 1, Some("02"), &[0, 3]),
    ];
    let pair = vec![
        column(0, 0, None, &[2, 2]),
        column(1, 0, Some("02"), &[0, 3]),
    ];
    let last = vec![column(0, 0, None, &[3]), column(0, 0, None, &[4])];
    let joined = vec![
        column(0, 0, None, &[2, 2, 3]),
        column(1, 0, Some("06"), &[0, 3, 4]),
    ];
    let expected = [
        (1, vec![17, 17, 16], vec![first, second, last.clone()]),
        (2, vec![33, 16], vec![pair, last]),
        (3, vec![49], vec![joined]),
    ];
    let (pin, producer, _) = &case.trust;
    for (batch_rows, nbytes, layouts) in expected {
        let opened = open_saved_read(
            &case_reference(&case),
            &s(&case.job),
            &s(&case.generation),
            &s(case.snapshot.checkpoint.as_deref().expect("checkpoint")),
            &s(&new_consumer_identity()),
            &op(),
            &op(),
            &s(pin),
            &s(producer),
            &compiled(&case),
            &values(&case),
            &s("complete_capture"),
            &int(case.snapshot.frontier),
            &s("public-r1"),
            &s("postgres_rows"),
            &int(batch_rows),
            &int(60),
            &Value::None,
            forge::supported(),
        )
        .expect("open_saved_read");
        let mut records = Vec::new();
        while let SavedBatchOrSavedReadEnd::SavedBatch(offered) =
            opened.next(&int(batch_rows), &op()).expect("next")
        {
            records.push((layout(&offered.batch), layout(&copied(&offered.batch))));
            opened.ack(Some(&offered), &op()).expect("ack");
        }
        opened.close().expect("close");
        let sizes: Vec<_> = records.iter().map(|((n, _), _)| *n).collect();
        assert_eq!(sizes, nbytes, "{batch_rows}");
        let own: Vec<_> = records.iter().map(|((_, l), _)| l.clone()).collect();
        assert_eq!(own, layouts, "{batch_rows}");
        let copies: Vec<_> = records.iter().map(|(_, (_, l))| l.clone()).collect();
        assert_eq!(copies, layouts, "{batch_rows}");
    }
}
