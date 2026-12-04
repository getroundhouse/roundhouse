//! Says the model's API refused a request as the real CLI does: a message the CLI writes in the model's place, then the
//! turn ends for the API's error.

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::emit;
use crate::turn::{Turn, message_id};

/// Made up, with an address, as the real one's has.
pub(crate) const SAID: &str = "You've reached your usage limit. Manage it at https://example.com/usage, to continue.";

/// In seconds, as the CLI says it.
pub(crate) const RESETS_AT: i64 = 1_700_000_000;

static FAILED: AtomicBool = AtomicBool::new(false);

pub(crate) fn request(turn: &Turn, error: &str) -> bool {
    let limit =
        (error == "rate_limit").then(|| json!({"rate_limit_info": {"status": "rejected", "resetsAt": RESETS_AT}}));
    emit(
        turn.out,
        turn.named(
            json!({"type": "assistant", "parent_tool_use_id": turn.parent(), "session_id": turn.config.session_id,
            "message": {"id": message_id(), "model": "<synthetic>", "role": "assistant",
                "content": [{"type": "text", "text": SAID}]},
            "error": error, "is_api_error_message": true, "api_error_status": 429, "api_error_params": limit}),
        ),
    );
    FAILED.store(true, Ordering::SeqCst);
    true
}

pub(crate) fn retrying(turn: &Turn) {
    emit(
        turn.out,
        json!({"type": "system", "subtype": "api_retry", "attempt": 2, "max_retries": 10, "retry_delay_ms": 1_204,
            "error_status": 503, "error": "server_error", "session_id": turn.config.session_id, "uuid": message_id()}),
    );
}

/// The next turn starts without the failure.
pub(crate) fn ended(session_id: &str) -> Option<Value> {
    FAILED.swap(false, Ordering::SeqCst).then(|| {
        json!({"type": "result", "subtype": "success", "is_error": true, "terminal_reason": "api_error",
            "api_error_status": 429, "result": SAID, "duration_ms": 1, "num_turns": 1, "total_cost_usd": 0.0,
            "session_id": session_id})
    })
}
