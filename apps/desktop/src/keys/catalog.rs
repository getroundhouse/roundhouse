//! The reference names each use of an action. The same Find action searches a chat or a file, for example.
//! Input events and gestures without a GPUI action have their own entries here.

use client_ui::model_selection::{ChooseModel, LeavePicker, NextOption, PreviousOption};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{self, Enter};
use gpui_kit::{Action, App};

use super::display::shortcuts;
use crate::app::hubs::SwitchHub;

pub(crate) struct Entry {
    pub name: String,
    pub keys: Vec<String>,
}

pub(crate) struct Section {
    pub title: &'static str,
    pub icon: Lucide,
    pub aliases: &'static [&'static str],
    pub rows: Vec<Entry>,
    pub note: Option<&'static str>,
}

impl Section {
    fn new(title: &'static str, icon: Lucide) -> Self {
        Self { title, icon, aliases: &[], rows: Vec::new(), note: None }
    }

    fn add(&mut self, name: &str, keys: Vec<String>) {
        if !keys.is_empty() {
            self.rows.push(Entry { name: name.to_owned(), keys });
        }
    }

    fn action(&mut self, name: &str, action: &dyn Action, cx: &App) {
        self.add(name, shortcuts(action, None, cx));
    }

    fn in_context(&mut self, name: &str, context: &str, actions: &[&dyn Action], cx: &App) {
        self.add(name, actions.iter().flat_map(|action| shortcuts(*action, Some(context), cx)).collect());
    }

    fn input(&mut self, name: &str, keys: &[&str]) {
        self.add(name, keys.iter().map(|s| (*s).to_owned()).collect());
    }
}

/// Named once for the reference and the palette. Unnumbered hubs can still be chosen by name.
pub(crate) fn hub_actions(saved: &[crate::app::PairedHub]) -> impl Iterator<Item = (SwitchHub, &str)> {
    let fixed = [
        (SwitchHub::Next, "Next hub"),
        (SwitchHub::Previous, "Previous hub"),
        (SwitchHub::At(0), crate::names::THIS_MACHINE),
    ];
    fixed.into_iter().chain(saved.iter().enumerate().map(|(i, hub)| (SwitchHub::At(i + 1), hub.hub_name.as_str())))
}

pub(crate) fn catalog(cx: &App) -> Vec<Section> {
    let mut work = Section::new("Workspaces", Lucide::PanelLeft);
    work.action("Find a workspace or run a command", &crate::OpenPalette, cx);
    work.action("New workspace", &crate::NewWorkspace, cx);
    work.action("Workspace above", &crate::PreviousWorkspace, cx);
    work.action("Workspace below", &crate::NextWorkspace, cx);
    work.action("Back", &crate::GoBack, cx);
    work.action("Forward", &crate::GoForward, cx);
    let mut actions = Section::new("Workspace actions", Lucide::PanelLeft);
    actions.action("Archive workspace", &crate::ArchiveWorkspace, cx);
    actions.action("Mark workspace read or unread", &crate::MarkWorkspace, cx);
    actions.action("Show or hide sidebar", &crate::ToggleSidebar, cx);
    actions.action("Show or hide sidebar of changes", &crate::ToggleDiff, cx);
    actions.action("Ask for a pull request", &crate::CreatePullRequest, cx);

    let mut tabs = Section::new("Chats and terminals", Lucide::MessagesSquare);
    tabs.action("New chat", &crate::NewChat, cx);
    tabs.action("New terminal", &crate::NewTerminal, cx);
    tabs.action("Close tab", &crate::CloseChat, cx);
    tabs.action("Previous tab", &crate::PreviousChat, cx);
    tabs.action("Next tab", &crate::NextChat, cx);

    let mut hubs = Section::new("Hubs", Lucide::Server);
    hubs.aliases = &["switch hubs", "cycle hubs", "go to hub"];
    for (action, name) in hub_actions(&crate::settings::get(cx).hubs) {
        hubs.action(name, &action, cx);
    }
    hubs.note = Some("In a terminal, hub shortcuts go to the running program.");

    let mut sections = vec![
        work,
        tabs,
        hubs,
        actions,
        composer(cx),
        model_picker(cx),
        transcript(cx),
        palette(cx),
        changes(),
        files(cx),
        terminal(cx),
    ];
    sections.extend(other_areas(cx));
    sections
}

pub(crate) const SEND: Enter = Enter { secondary: false, shift: false };
const LINE: Enter = Enter { secondary: false, shift: true };

fn composer(cx: &App) -> Section {
    let mut section = Section::new("Composer", Lucide::Pencil);
    section.action("Send a prompt or steer the agent", &SEND, cx);
    section.action("Queue a prompt", &Enter { secondary: true, shift: false }, cx);
    section.action("Add a line to a prompt", &LINE, cx);
    section.action("Stop the agent’s turn", &crate::StopAgent, cx);
    section.action("Open the model picker and search models", &ChooseModel::Search, cx);
    section.action("Lower model level", &ChooseModel::Lower, cx);
    section.action("Raise model level", &ChooseModel::Higher, cx);
    section.action("Reset model selection", &crate::ResetModel, cx);
    for index in 0..protocol::model_scale::ModelPreferences::MAX_LEVELS {
        section.action(&format!("Choose level {}", index + 1), &ChooseModel::At(index), cx);
    }
    section.action("Toggle plan mode", &crate::TogglePlanMode, cx);
    section.action("Scroll the chat up a page", &crate::ChatPageUp, cx);
    section.action("Scroll the chat down a page", &crate::ChatPageDown, cx);
    section.action("Save a queued prompt while editing", &SEND, cx);
    section.input("Cancel editing a queued prompt", &["escape"]);
    section
}

fn model_picker(cx: &App) -> Section {
    let mut picker = Section::new("Model picker", Lucide::Brain);
    picker.in_context("Browse levels", "Input", &[&input::MoveLeft, &input::MoveRight], cx);
    picker.in_context("Highlight a choice", "Input", &[&input::MoveUp, &input::MoveDown], cx);
    let mut cycle = shortcuts(&NextOption, None, cx);
    cycle.extend(shortcuts(&PreviousOption, None, cx));
    picker.add("Move between models, effort and speed", cycle);
    picker.action("Apply the highlighted choice", &SEND, cx);
    picker.action("Clear search or close the picker", &LeavePicker, cx);
    picker
}

fn transcript(cx: &App) -> Section {
    let mut section = Section::new("Transcript", Lucide::MessagesSquare);
    section.action("Previous prompt", &client_transcript::StepBack, cx);
    section.action("Next prompt", &client_transcript::StepOn, cx);
    section.action("Select to the start of the prompt", &client_transcript::SelectStepBack, cx);
    section.action("Select to the end of the prompt", &client_transcript::SelectStepOn, cx);
    section.action("Return to the composer", &crate::BackToComposer, cx);
    section.action("Find in this chat", &crate::Find, cx);
    section.action("Show or hide chat diagnostics", &crate::ToggleChatDiagnostics, cx);
    matches(&mut section, cx);
    reading(&mut section, cx);
    section.note = Some("You can move between prompts while typing in the composer.");
    section
}

fn reading(section: &mut Section, cx: &App) {
    use gpui_kit::base::actions::{SelectDown, SelectLeft, SelectRight, SelectUp};
    let mut add = |name, actions: &[&dyn Action]| section.in_context(name, client_transcript::KEY_CONTEXT, actions, cx);
    add("Scroll a line", &[&input::MoveUp, &input::MoveDown]);
    add("Scroll a page", &[&input::MovePageUp, &input::MovePageDown]);
    add("Go to the start or end", &[&input::MoveToStart, &input::MoveToEnd]);
    add("Extend selection", &[&SelectLeft, &SelectRight, &SelectUp, &SelectDown]);
    add("Select a word to the left", &[&input::SelectToPreviousWordStart]);
    add("Select a word to the right", &[&input::SelectToNextWordEnd]);
}

fn matches(section: &mut Section, cx: &App) {
    section.action("Next match", &crate::FindNext, cx);
    section.action("Previous match", &crate::FindPrevious, cx);
    section.input("Next or previous match in the Find bar", &["enter", "shift-enter"]);
    section.input("Close Find", &["escape"]);
}

fn palette(cx: &App) -> Section {
    let mut section = Section::new("Command palette and search", Lucide::Search);
    section.input("Show commands only", &[">"]);
    section.action("Search transcripts", &crate::SearchTranscripts, cx);
    section.action("Search transcripts or preview a result in a narrow window", &crate::ExpandPalette, cx);
    section.input("Move between results", &["up", "down"]);
    section.input("Focus filters", &["tab"]);
    section.input("Open the selected result", &["enter"]);
    section.action("Next matching message", &crate::FindNext, cx);
    section.action("Previous matching message", &crate::FindPrevious, cx);
    section.action("Back to results, back to the palette or close search", &crate::LeavePalette, cx);
    section
}

fn changes() -> Section {
    let mut section = Section::new("Changes", Lucide::GitBranch);
    section.aliases = &["stack", "comparison"];
    section.input("Move the tip in the stack", &["up", "down"]);
    section.input("Move the base in the stack", &["shift-up", "shift-down"]);
    section.input("Return to Checkout", &["home"]);
    section.input("Preview a base with the picker open", &["up", "down"]);
    section.input("Choose the previewed base", &["enter"]);
    section.input("Choose the first result when searching for a base", &["enter"]);
    section.input("Cancel the base picker", &["escape"]);
    section
}

fn files(cx: &App) -> Section {
    let mut section = Section::new("Files and diffs", Lucide::FileText);
    section.action("Find in a file or diff", &crate::Find, cx);
    matches(&mut section, cx);
    section.input("Clear the linked line highlight", &["escape"]);
    section.action("Save file", &crate::SaveFile, cx);
    section.action("Compare images before and after", &crate::FlipImage, cx);
    section.input("Save a review comment", &["enter"]);
    let mut add = |name, actions: &[&dyn Action]| section.in_context(name, "Input", actions, cx);
    add("Move the caret", &[&input::MoveLeft, &input::MoveRight, &input::MoveUp, &input::MoveDown]);
    add("Move a page", &[&input::MovePageUp, &input::MovePageDown]);
    add("Go to the start or end of a line", &[&input::MoveHome, &input::MoveEnd]);
    add("Go to the start or end of a file", &[&input::MoveToStart, &input::MoveToEnd]);
    section.note = Some("Hold Shift while moving to extend the selection.");
    section
}

fn terminal(cx: &App) -> Section {
    let mut section = Section::new("Terminal", Lucide::SquareTerminal);
    let mut add =
        |name, action: &dyn Action| section.add(name, shortcuts(action, Some(terminal_view::KEY_CONTEXT), cx));
    add("Copy", &input::Copy);
    add("Paste", &input::Paste);
    add("Select all", &input::SelectAll);
    add("Close terminal", &crate::CloseChat);
    add("New workspace", &crate::NewWorkspace);
    add("Quit Roundhouse", &crate::Quit);
    section.action("New terminal", &crate::NewTerminal, cx);
    if cx.platform_info().is_mac() {
        section.input("Start or end of the command line", &["cmd-left", "cmd-right"]);
        section.input("Move one word", &["alt-left", "alt-right"]);
        section.input("Delete back to the start of the line", &["cmd-backspace"]);
    }
    section.note = Some("Other keys may go to the program in the terminal.");
    section
}

fn other_areas(cx: &App) -> Vec<Section> {
    let mut settings = Section::new("Settings", Lucide::Settings);
    settings.action("Search settings", &crate::FindSetting, cx);
    settings.action("Go back from Settings", &crate::CloseSettings, cx);
    settings.action("Close the open panel", &crate::CloseSettingsPanel, cx);

    let mut navigation = Section::new("Rendered Markdown and proposals", Lucide::ScrollText);
    navigation.action("Previous heading or part", &client_transcript::StepBack, cx);
    navigation.action("Next heading or part", &client_transcript::StepOn, cx);
    navigation.action("Select to the previous heading or part", &client_transcript::SelectStepBack, cx);
    navigation.action("Select to the next heading or part", &client_transcript::SelectStepOn, cx);
    reading(&mut navigation, cx);

    let mut images = Section::new("Images", Lucide::Image);
    images.action("Zoom in", &image_view::ZoomIn, cx);
    images.action("Zoom out", &image_view::ZoomOut, cx);
    images.action("Actual size", &image_view::ZoomToActualSize, cx);
    images.action("Fit image to tab", &image_view::ZoomToFit, cx);
    images.input("Close image", &["escape"]);
    images.note = Some(if cx.platform_info().is_mac() {
        "Hold Command and scroll to zoom around the pointer."
    } else {
        "Hold Ctrl and scroll to zoom around the pointer."
    });

    let mut app = Section::new("Roundhouse", Lucide::Laptop);
    app.action("Open Settings", &crate::OpenSettings, cx);
    app.action("Open menus", &crate::ToggleMenus, cx);
    app.input("Open the right-click menu", &["shift-f10"]);
    app.action("Hide Roundhouse", &crate::Hide, cx);
    app.action("Hide other apps", &crate::HideOthers, cx);
    app.action("Minimize window", &crate::Minimize, cx);
    app.action("Quit Roundhouse", &crate::Quit, cx);

    let mut editing = Section::new("Editing text", Lucide::Pencil);
    editing.action("Select all", &input::SelectAll, cx);
    editing.action("Copy", &input::Copy, cx);
    editing.action("Cut", &input::Cut, cx);
    editing.action("Paste", &input::Paste, cx);
    editing.action("Undo", &input::Undo, cx);
    editing.action("Redo", &input::Redo, cx);

    let mut sections = vec![settings, navigation, images, editing, app];
    sections.extend(dialogs(cx));
    sections
}

fn dialogs(cx: &App) -> Vec<Section> {
    let mut card = Section::new("Question cards in the chat", Lucide::MessageCircleQuestionMark);
    card.in_context(
        "Previous or next question when outside the text field",
        client_transcript::QuestionCard::KEY_CONTEXT,
        &[&input::MoveLeft, &input::MoveRight],
        cx,
    );
    card.action("Send answers on the focused card", &client_transcript::QuestionCard::SEND, cx);
    card.action("Add a line to an answer or note", &SEND, cx);
    let mut question = Section::new("Questions in the composer’s place", Lucide::CircleQuestionMark);
    question.input("Choose a numbered option", &["1", "2", "3", "4", "5", "6", "7", "8", "9"]);
    question.input("Type another answer", &["0"]);
    question.input("Previous or next question", &["left", "right"]);
    question.input("Continue or send answers", &["enter"]);
    question.input("Leave the answer field", &["escape"]);
    question.input("Scroll the chat", &["pageup", "pagedown"]);
    question.action("Previous prompt", &client_transcript::StepBack, cx);
    question.action("Next prompt", &client_transcript::StepOn, cx);
    let mut workspace = Section::new("New workspace", Lucide::Plus);
    workspace.action("Create workspace", &SEND, cx);
    workspace.action("Add a line", &LINE, cx);
    workspace.action("Toggle plan mode", &crate::TogglePlanMode, cx);
    workspace.input("Close and keep draft", &["escape"]);
    let mut project = Section::new("Add project", Lucide::Folder);
    project.input("Previous or next repository", &["up", "down"]);
    project.input("Add selected repositories", &["enter"]);
    project.input("Close", &["escape"]);
    let mut sections = vec![card, question, workspace, project];
    if crate::dictating::runs_here(cx) {
        let mut voice = Section::new("Dictation", Lucide::Mic);
        voice.input("Hold to dictate after a pause", &["space"]);
        voice.action("Hold to dictate immediately", &dictation_ui::HoldToDictate, cx);
        voice.action("Cancel dictation", &dictation_ui::CancelDictation, cx);
        if crate::conversing::converses_here(cx) {
            voice.action("Start conversation mode", &crate::ConversationMode, cx);
        }
        if cx.platform_info().is_mac() {
            voice.input("Hold right Command to dictate in other apps", &["cmd"]);
        }
        sections.push(voice);
    }
    sections
}
