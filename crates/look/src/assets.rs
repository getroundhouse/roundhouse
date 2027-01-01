use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

use crate::file_icon_asset;

// Only these are embedded, rather than the whole catalog, which would add every icon to the app.
gpui_kit::assets::icon_assets!(
    Icons,
    [
        Activity,
        AppWindow,
        Archive,
        ArchiveRestore,
        ArrowLeftRight,
        ArrowUpRight,
        AudioLines,
        BellOff,
        BookMarked,
        Brain,
        ChartColumn,
        Circle,
        CircleDot,
        CircleFadingArrowUp,
        CircleMinus,
        CircleSlash,
        Cloud,
        CodeXml,
        CornerDownRight,
        Download,
        FilePen,
        FilePlus,
        Files,
        FoldVertical,
        FolderPlus,
        Funnel,
        GitBranch,
        GitCompare,
        GitMerge,
        GitPullRequest,
        GitPullRequestClosed,
        GitPullRequestDraft,
        Goal,
        GripVertical,
        ImagePlus,
        KeyRound,
        Laptop,
        LayoutGrid,
        Lightbulb,
        Link,
        ListChecks,
        ListPlus,
        ListTree,
        Mail,
        MailOpen,
        MessageCircleQuestionMark,
        MessageSquare,
        MessageSquarePlus,
        MessageSquareX,
        MessagesSquare,
        NotebookPen,
        Paperclip,
        Pencil,
        PencilSparkles,
        Pin,
        PinOff,
        Plug,
        Reply,
        RotateCcw,
        Route,
        Server,
        Split,
        Terminal,
        TrainFront,
        Trash,
        Unlink,
        Volume2,
        VolumeX,
        Wifi,
        Wrench,
    ]
);

/// The icons of what every client shares, after an app's icons.
#[derive(Clone, Copy, Debug, Default)]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(icon) = file_icon_asset(path) {
            return Ok(Some(Cow::Borrowed(icon)));
        }
        match Icons.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut found = Icons.list(path)?;
        found.extend(gpui_kit::assets::Assets.list(path)?);
        Ok(found)
    }
}
