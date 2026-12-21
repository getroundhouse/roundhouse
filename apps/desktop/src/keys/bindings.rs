//! A shortcut a Mac has on Cmd is bound with `secondary`, which is Cmd on a Mac and Ctrl elsewhere, since off the Mac
//! `cmd` is the Windows or Super key, which the system keeps for itself.
//!
//! A shortcut bound with no context takes its key wherever focus is, since GPUI ranks a binding without a context with
//! the deepest, and the app's binding wins over the kit's, as it's bound after. So a view that needs one of these keys
//! for itself, as a terminal does Ctrl+W, has to be left out of where it's bound.
//!
//! Off the Mac, a terminal's program has every key but those on Ctrl and Shift, and Ctrl+Tab and Ctrl+Shift+Tab, as
//! terminal apps have them, so the app's other shortcuts are left out of a terminal there.

use std::rc::Rc;

use client_transcript::{QuestionCard, SelectStepBack, SelectStepOn, StepBack, StepOn};
use gpui_kit::base::actions::{SelectDown, SelectLeft, SelectRight, SelectUp};
use gpui_kit::component::input::{
    MoveDown, MoveLeft, MovePageDown, MovePageUp, MoveRight, MoveToEnd, MoveToStart, MoveUp, SelectAll,
    SelectToNextWordEnd, SelectToPreviousWordStart,
};
use gpui_kit::{Action, App, KeyBinding, KeyBindingContextPredicate, NoAction};

use crate::app::hubs::SwitchHub;
use crate::workspace_pane::CHAT_KEY_CONTEXT;
use crate::{
    ArchiveWorkspace, BackToComposer, ChatPageDown, ChatPageUp, CloseChat, CloseSettings, CloseSettingsPanel,
    ConversationMode, CreatePullRequest, Find, FindNext, FindPrevious, FindSetting, FlipImage, GoBack, GoForward, Hide,
    HideOthers, MarkWorkspace, Minimize, NewChat, NewTerminal, NewWorkspace, NextChat, NextWorkspace, OpenSettings,
    PreviousChat, PreviousWorkspace, Quit, SaveFile, StopAgent, ToggleDiff, ToggleMenus, TogglePlanMode, ToggleSidebar,
    composing, image_diff, settings,
};

/// Only a Mac hides an app, and elsewhere the system minimizes a window itself.
fn set_keys_only_a_mac_has(cx: &mut App) {
    if cx.platform_info().is_mac() {
        cx.bind_keys([
            key("secondary-h", Hide, None, cx),
            key("alt-secondary-h", HideOthers, None, cx),
            key("secondary-m", Minimize, None, cx),
        ]);
    }
}

/// The keys Windows and Linux have besides a Mac's: those a terminal there leaves to its program, and a search's.
fn set_keys_off_a_mac(outside_a_terminal: &str, cx: &mut App) {
    let in_a_terminal = Some(terminal_view::KEY_CONTEXT);
    cx.bind_keys([
        key("ctrl-shift-w", CloseChat, in_a_terminal, cx),
        key("ctrl-shift-n", NewWorkspace, in_a_terminal, cx),
        key("ctrl-shift-q", Quit, in_a_terminal, cx),
        // As Windows and Linux apps have them, besides the keys a Mac has. Bound first, since the kit shows the
        // key bound to an action last, which is then the one a Mac has too.
        key("f3", FindNext, Some(outside_a_terminal), cx),
        key("shift-f3", FindPrevious, Some(outside_a_terminal), cx),
    ]);
}

/// Binds the app's keys, after the kit's.
pub(crate) fn set(cx: &mut App) {
    set_keys_only_a_mac_has(cx);
    bind_hubs(cx);
    bind_question_card(cx);
    let outside_a_terminal = (!cx.platform_info().is_mac()).then(|| format!("!{}", terminal_view::KEY_CONTEXT));
    if crate::menus::System::THIS.draws_the_menus() {
        // GPUI can bind Alt pressed alone, but sends it for any press of Alt let go with no key between, even over a
        // click, or as Alt-Tab comes back to the window, which would open the menus by surprise.
        cx.bind_keys([key("f10", ToggleMenus, outside_a_terminal.as_deref(), cx)]);
    }
    if let Some(outside_a_terminal) = outside_a_terminal.as_deref() {
        set_keys_off_a_mac(outside_a_terminal, cx);
    }
    let outside_a_terminal = outside_a_terminal.as_deref();
    let in_settings = Some(settings::KEY_CONTEXT);
    let in_a_file_s_lines = format!("{} > Input", crate::file_view::KEY_CONTEXT);
    cx.bind_keys([
        key("secondary-q", Quit, outside_a_terminal, cx),
        key("secondary-,", OpenSettings, outside_a_terminal, cx),
        key("escape", CloseSettings, in_settings, cx),
        // Bound after Settings' own Escape, so it's tried first, and Escape closes a panel open there before Settings.
        key("escape", CloseSettingsPanel, in_settings, cx),
        // Only while Settings shows. Otherwise the same key closes a chat.
        key("secondary-w", CloseSettings, in_settings, cx),
        key(settings::FIND_KEY, FindSetting, in_settings, cx),
        key("secondary-enter", crate::ExpandPalette, Some("Palette > Input"), cx),
        key("escape", crate::LeavePalette, Some("Palette > Input"), cx),
        key("secondary-k", crate::OpenPalette, outside_a_terminal, cx),
        key("secondary-shift-k", crate::SearchTranscripts, None, cx),
        key("secondary-n", NewWorkspace, outside_a_terminal, cx),
        // Left out of a terminal, where off the Mac Ctrl+B is the program's, as tmux's prefix and back a character in
        // a shell. There the corner's button and the View menu hide it.
        key("secondary-b", ToggleSidebar, outside_a_terminal, cx),
        key("secondary-shift-b", ToggleDiff, None, cx),
        key("space", FlipImage, Some(image_diff::KEY_CONTEXT), cx),
        key("secondary-shift-p", CreatePullRequest, None, cx),
        // Left out of a terminal, whose Select All is Ctrl+Shift+A off the Mac. The terminal's binding is bound last,
        // so it would win anyway, but this keeps that from hanging on the order they're bound in.
        key("secondary-shift-a", ArchiveWorkspace, outside_a_terminal, cx),
        key("secondary-shift-u", MarkWorkspace, None, cx),
        key("secondary-.", StopAgent, outside_a_terminal, cx),
        key("shift-secondary-space", ConversationMode, outside_a_terminal, cx),
        // Where there's nowhere to go back or forward to, the key would go on to the text box's Outdent or Indent,
        // which move the line out or in. A file's lines leave it to Back and Forward, as the View menu shows them, so
        // at either end it does nothing. Bound before Back and Forward, so they win where there's somewhere to go.
        key("secondary-[", NoAction, Some(&in_a_file_s_lines), cx),
        key("secondary-]", NoAction, Some(&in_a_file_s_lines), cx),
        // Back and Forward, as in a browser. The workspace above and below in the sidebar are on the arrows, which the
        // app takes from a text box, where they'd add a cursor above or below.
        key("secondary-[", GoBack, outside_a_terminal, cx),
        key("secondary-]", GoForward, outside_a_terminal, cx),
        key("alt-secondary-up", PreviousWorkspace, outside_a_terminal, cx),
        key("alt-secondary-down", NextWorkspace, outside_a_terminal, cx),
        key("secondary-t", NewChat, outside_a_terminal, cx),
        key("secondary-shift-t", NewTerminal, None, cx),
        key("secondary-w", CloseChat, outside_a_terminal, cx),
        // Shift with a bracket comes as the brace it types, on every system, so that's what's bound. Bound before
        // Ctrl+Tab, so a Mac's menu bar, which shows the first binding, shows these, since it can't show Tab, and the
        // menus the app draws elsewhere, which show the last binding, show Ctrl+Tab, as Windows and Linux apps have
        // it.
        key("secondary-}", NextChat, None, cx),
        key("secondary-{", PreviousChat, None, cx),
        key("ctrl-tab", NextChat, None, cx),
        key("ctrl-shift-tab", PreviousChat, None, cx),
        // Left out of a terminal, as the app's other keys on Ctrl and a letter are, though nothing in a terminal is
        // saved or found, so it's never there to take them from the program. Save is bound beyond the file tab, which
        // alone takes it, since the menus the app draws off the Mac show only a key bound where focus is or
        // everywhere.
        key("secondary-s", SaveFile, outside_a_terminal, cx),
        key("secondary-f", Find, outside_a_terminal, cx),
        key("secondary-shift-d", crate::ToggleChatDiagnostics, outside_a_terminal, cx),
        key("secondary-g", FindNext, outside_a_terminal, cx),
        key("secondary-shift-g", FindPrevious, None, cx),
    ]);
    bind_composer(cx);
    image_view::bind_keys(cx);
    for bind in
        [bind_selecting, bind_scrolling, look::bind_hover_card_keys, dictation_ui::bind_keys, terminal_view::bind_keys]
    {
        bind(cx);
    }
}

fn bind_composer(cx: &mut App) {
    let prompt = format!("{} > Input", composing::KEY_CONTEXT);
    // Windows takes Ctrl-Escape for Start. Use the same number key on both Ctrl platforms.
    let reset = if cx.platform_info().is_mac() { "secondary-escape" } else { "secondary-0" };
    // Bind after the field's own Shift-Tab, so the composer's wins over outdent.
    cx.bind_keys([
        key("shift-tab", TogglePlanMode, Some(&prompt), cx),
        key(reset, crate::ResetModel, Some(&prompt), cx),
    ]);
    client_ui::model_selection::bind_picker_keys(&prompt, cx);
}

fn bind_question_card(cx: &mut App) {
    let card = Some(QuestionCard::KEY_CONTEXT);
    cx.bind_keys([
        key("secondary-enter", QuestionCard::SEND, card, cx),
        key("left", MoveLeft, card, cx),
        key("right", MoveRight, card, cx),
    ]);
}

fn bind_hubs(cx: &mut App) {
    let modifier = if cx.platform_info().is_mac() { "ctrl" } else { "alt" };
    let outside = format!("!{}", terminal_view::KEY_CONTEXT);
    let bind = |key_name: &str, action| key(&format!("{modifier}-{key_name}"), action, Some(&outside), cx);
    let mut bindings = vec![
        bind("`", SwitchHub::Next),
        // Shift with backtick can arrive as the tilde it types.
        bind("~", SwitchHub::Previous),
        bind("shift-`", SwitchHub::Previous),
    ];
    for (index, digit) in "1234567890".chars().enumerate() {
        bindings.push(bind(&digit.to_string(), SwitchHub::At(index)));
    }
    cx.bind_keys(bindings);
}

/// Select All, and copying, use the kit's own keys and bindings. The others move the end of what's selected that moved
/// last, with the keys and actions the kit's text boxes move theirs with.
fn bind_selecting(cx: &mut App) {
    let focused = Some(client_transcript::KEY_CONTEXT);
    // A word at a time is Option on a Mac, as in its text boxes, and Ctrl elsewhere, as in theirs.
    let by_word = if cx.platform_info().is_mac() { "alt-shift" } else { "ctrl-shift" };
    cx.bind_keys([
        key("secondary-a", SelectAll, focused, cx),
        key("shift-left", SelectLeft, focused, cx),
        key("shift-right", SelectRight, focused, cx),
        key(&format!("{by_word}-left"), SelectToPreviousWordStart, focused, cx),
        key(&format!("{by_word}-right"), SelectToNextWordEnd, focused, cx),
        key("shift-up", SelectUp, focused, cx),
        key("shift-down", SelectDown, focused, cx),
    ]);
}

/// Binds the actions a text box moves its cursor with, which scroll a view that has no cursor, as `client-transcript`
/// takes them.
fn bind_scrolling(cx: &mut App) {
    let focused = Some(client_transcript::KEY_CONTEXT);
    let around_a_chat = Some(CHAT_KEY_CONTEXT);
    // After the kit's bindings, in the composer and a question's row for typing an answer, so these win there, and in
    // Find's bar, which, as a text box of one line, lets Up and Down go on to the chat too.
    let typed_around_a_chat = format!("{CHAT_KEY_CONTEXT} > Input");
    let typed_around_a_chat = Some(typed_around_a_chat.as_str());
    let in_a_chat = format!("{CHAT_KEY_CONTEXT} > {}", client_transcript::KEY_CONTEXT);
    cx.bind_keys([
        key("up", MoveUp, focused, cx),
        key("down", MoveDown, focused, cx),
        key("pageup", MovePageUp, focused, cx),
        key("pagedown", MovePageDown, focused, cx),
        key("home", MoveToStart, focused, cx),
        key("end", MoveToEnd, focused, cx),
        key("pageup", ChatPageUp, around_a_chat, cx),
        key("pagedown", ChatPageDown, around_a_chat, cx),
        key("pageup", ChatPageUp, typed_around_a_chat, cx),
        key("pagedown", ChatPageDown, typed_around_a_chat, cx),
        key("escape", BackToComposer, Some(&in_a_chat), cx),
        key("alt-up", StepBack, focused, cx),
        key("alt-down", StepOn, focused, cx),
        key("alt-up", StepBack, around_a_chat, cx),
        key("alt-down", StepOn, around_a_chat, cx),
        key("alt-shift-up", SelectStepBack, focused, cx),
        key("alt-shift-down", SelectStepOn, focused, cx),
    ]);
}

/// GPUI reads `secondary` only in a binding it loads for the system it's running on, rather than one it makes from a
/// fixed string.
fn key(keys: &str, action: impl Action, context: Option<&str>, cx: &App) -> KeyBinding {
    // Each is a constant in the app's code, so one that doesn't parse is a mistake in it, as `KeyBinding::new` takes
    // it to be.
    let context = context.map(|context| match KeyBindingContextPredicate::parse(context) {
        Ok(predicate) => Rc::new(predicate),
        Err(e) => panic!("the key context {context:?} doesn't parse: {e}"),
    });
    match KeyBinding::load(keys, Box::new(action), context, false, None, cx) {
        Ok(binding) => binding,
        Err(e) => panic!("the keys {keys:?} don't parse: {e}"),
    }
}
