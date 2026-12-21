use crate::catalog::model::Column;

pub(super) const DEVICE: Column = Column::new("device", "VARCHAR", "Device ID authenticated by the hub.");
pub(super) const PRODUCER: Column = Column::new(
    "producer",
    "VARCHAR",
    "UUID of the client process that recorded the data. Queued batches keep this ID across restarts.",
);

pub(super) const ORIGIN: &[Column] = &[
    DEVICE,
    PRODUCER,
    Column::new("batch", "UBIGINT", "Delivery sequence number for this device, producer and signal, counted from 1."),
    Column::new(
        "received_ms",
        "BIGINT",
        "When the hub committed the batch, by the hub's clock, in milliseconds since the Unix epoch.",
    )
    .unit("ms"),
    Column::new(
        "age_ms",
        "UBIGINT",
        "How long the batch waited for delivery, measured by the client's monotonic clock.",
    )
    .unit("ms"),
    Column::new("weight", "UBIGINT", "Estimated bytes of the row, counted against its signal's volume allowance.")
        .unit("By"),
];

/// Read one with the helpers each signal's attributes name, such as `attributes.get_int('audio_ms')`.
pub(super) const ATTRIBUTES: Column = Column::new(
    "attributes",
    "STRUCT(\"name\" VARCHAR, int_value BIGINT, double_value DOUBLE, bool_value BOOLEAN, \"label\" VARCHAR)[]",
    "Scalar attributes as a list. Read one with attributes.get_bool('key'), get_int, get_double or get_text, which \
     give NULL for a missing key or another type. A recorded false stays false.",
);

pub(super) fn columns(parts: &[&[Column]]) -> Vec<Column> {
    parts.concat()
}

/// One SQL statement, a line at a time.
pub(super) fn sql(lines: &[&str]) -> String {
    lines.join("\n")
}
