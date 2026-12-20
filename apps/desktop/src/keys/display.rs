use gpui_kit::{Action, App, KeyBindingContextPredicate};

/// GPUI gives the last binding precedence for display. A terminal may have a different shortcut for the same action.
pub(crate) fn primary(action: &dyn Action, cx: &App) -> Option<String> {
    shortcuts(action, None, cx).into_iter().next()
}

pub(super) fn shortcuts(action: &dyn Action, context: Option<&str>, cx: &App) -> Vec<String> {
    let os = cx.platform_info().os;
    let mut keys = Vec::new();
    for binding in cx.key_bindings().borrow().bindings_for_action(action).rev() {
        // The kit reuses its editing actions in a transcript, a field and a terminal, with different keys.
        let predicate = binding.predicate();
        let named = match predicate.as_deref() {
            Some(KeyBindingContextPredicate::Identifier(name)) => Some(name.as_ref()),
            _ => None,
        };
        let applies = match context {
            Some(name) => named == Some(name),
            None => named != Some(terminal_view::KEY_CONTEXT),
        };
        if !applies {
            continue;
        }
        let [stroke] = binding.keystrokes() else { continue };
        let key = readable(&stroke.unparse(os));
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

// Some systems report the character typed with Shift. Teach the physical keys, once for both spellings.
fn readable(binding: &str) -> String {
    let mut key = binding.to_owned();
    for (symbol, name) in [("~", "shift-backtick"), ("`", "backtick"), ("{", "shift-["), ("}", "shift-]")] {
        if let Some(prefix) = binding.strip_suffix(symbol) {
            key = format!("{prefix}{name}");
        }
    }
    key
}
