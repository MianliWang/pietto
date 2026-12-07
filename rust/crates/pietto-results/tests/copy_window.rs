//! `_copy_batch` keeps a rebatched slice's layout in its window, as 0.2.3's
//! `pa.Array.from_buffers(type, len, parent buffers, offset=slice offset, null_count=-1)` does:
//! the slice's offset, its member's whole buffers and the member's bitmap, even where the slice
//! holds no NULL (lane l3savedlayout; `stage2/prep/l3bitmap/runs/saved-before-vpure.json`, a
//! saved result whose member 0 is `(2, None), (2, 3)`, read with `batch_rows=1`).

use std::sync::Arc;

use arrow_array::builder::{BooleanBuilder, Int64Builder, ListBuilder, StringBuilder};
use arrow_array::{ArrayRef, RecordBatch};
use arrow_data::ArrayData;
use arrow_schema::{DataType, Field, Schema};
use pietto_results::_project::project_arrow_interop::_copy_batch;
use pietto_results::_project::project_arrow_result::Carrier;

fn int64(values: &[Option<i64>]) -> ArrayRef {
    let mut builder = Int64Builder::new();
    builder.extend(values.iter().copied());
    Arc::new(builder.finish())
}

fn batch(columns: Vec<ArrayRef>) -> RecordBatch {
    let fields: Vec<_> = (columns.iter().enumerate())
        .map(|(i, c)| Field::new(format!("c{i}"), c.data_type().clone(), true))
        .collect();
    RecordBatch::try_new(Arc::new(Schema::new(fields)), columns).expect("a batch")
}

/// `(offset, null count, bitmap bytes, every buffer's bytes)` of a window column.
type Layout = (usize, Option<usize>, Option<Vec<u8>>, Vec<Vec<u8>>);

fn layout(data: &ArrayData) -> Layout {
    let nulls = data.nulls();
    let bitmap = nulls.map(|n| {
        assert_eq!(
            n.offset(),
            data.offset(),
            "the bitmap is aligned with the values"
        );
        n.buffer().as_slice().to_vec()
    });
    let buffers = data
        .buffers()
        .iter()
        .map(|b| b.as_slice().to_vec())
        .collect();
    (
        data.offset(),
        nulls.map(|n| n.null_count()),
        bitmap,
        buffers,
    )
}

fn le(values: &[i64]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

#[test]
fn a_rebatched_slice_keeps_its_offset_buffers_and_bitmap() {
    let member = batch(vec![int64(&[Some(2), Some(2)]), int64(&[None, Some(3)])]);
    // 0.2.3, batch_rows=1, batch 2: `[0, 1, [null, [16, 02..02..]]]`,
    // `[0, 1, [[1, "02"], [16, 00..03..]]]`.
    let copy = _copy_batch(&Carrier::from(&member).slice(1, 1), None).expect("a copy");
    assert_eq!(layout(&copy.window[0]), (1, None, None, vec![le(&[2, 2])]));
    assert_eq!(
        layout(&copy.window[1]),
        (1, Some(0), Some(vec![0x02]), vec![le(&[0, 3])])
    );
    // Batch 1: `[1, 0, [[1, "02"], [16, ...]]]` (the consumer imports the first 8 bytes).
    let first = _copy_batch(&Carrier::from(&member).slice(0, 1), None).expect("a copy");
    assert_eq!(
        layout(&first.window[1]),
        (0, Some(1), Some(vec![0x02]), vec![le(&[0, 3])])
    );
    // R-W9-48 2b's figure is the source's; the RecordBatch's columns still drop the bitmap.
    let source = Carrier::from(&member).slice(1, 1);
    assert_eq!(copy.retained(), source.retained());
    assert_eq!(copy.retained(), 33);
    assert!(copy.batch.column(1).nulls().is_none());
}

#[test]
fn a_slice_before_its_member_s_null_keeps_the_bitmap() {
    let mut texts = StringBuilder::new();
    texts.extend([Some("ab"), Some("c"), None]);
    let mut flags = BooleanBuilder::new();
    flags.extend([Some(true), Some(false), None]);
    let mut lists = ListBuilder::new(Int64Builder::new());
    lists.append_value([Some(1), Some(2)]);
    lists.append_value([Some(3)]);
    lists.append_null();
    let columns: Vec<ArrayRef> = vec![
        int64(&[Some(7), Some(8), None]),
        Arc::new(texts.finish()),
        Arc::new(flags.finish()),
        Arc::new(lists.finish()),
    ];
    let member = batch(columns);
    let source = Carrier::from(&member).slice(1, 1);
    let copy = _copy_batch(&source, None).expect("a copy");
    for (i, (copied, sliced)) in copy.window.iter().zip(&source.window).enumerate() {
        let kind = member.schema().field(i).data_type().clone();
        if matches!(kind, DataType::List(_)) {
            // `_nested`: the list's own offsets, validity and offset; the values copied whole.
            let (o, n, bitmap, buffers) = layout(copied);
            assert_eq!((o, n, bitmap), (1, Some(0), Some(vec![0b011])), "{kind}");
            assert_eq!(buffers, layout(sliced).3, "{kind}");
            continue;
        }
        assert_eq!(layout(copied), layout(sliced), "{kind}");
        assert_eq!(copied.nulls().map(|n| n.null_count()), Some(0), "{kind}");
    }
    assert_eq!(copy.retained(), source.retained());
}

#[test]
fn a_member_without_a_null_has_no_bitmap() {
    let member = batch(vec![int64(&[Some(1), Some(2), Some(3)])]);
    let copy = _copy_batch(&Carrier::from(&member).slice(1, 2), None).expect("a copy");
    assert_eq!(
        layout(&copy.window[0]),
        (1, None, None, vec![le(&[1, 2, 3])])
    );
}
