use crate::diagrams::Palette;
use protocol::attachment::AttachmentBytes;
use protocol::event::LinkedImage;
use protocol::model::{AttachmentId, SessionId, WorkspaceId};
use std::sync::Arc;

/// Where the images a text points to are read from.
#[derive(Clone)]
pub(crate) enum ReadFrom {
    /// A chat, each of whose texts names the copies the hub kept of the images it points to.
    Chat(SessionId),
    /// A file in a workspace's worktree, whose images are read from the worktree as they are now. `folder` is the
    /// file's, as `docs` is for `docs/plan.md`, and an address that doesn't start with `/` is from there.
    Worktree { workspace: WorkspaceId, folder: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Source {
    /// The copy the hub kept when the text came.
    Kept {
        session: SessionId,
        id: AttachmentId,
    },
    /// Read a part at a time as it plays, rather than whole.
    Video {
        session: SessionId,
        id: AttachmentId,
    },
    /// As it is in the worktree now, which reading it says is an image or a video.
    Worktree {
        workspace: WorkspaceId,
        path: String,
    },
    Embedded(String),
    Diagram(Arc<str>, Palette),
}

impl ReadFrom {
    /// `None` if it isn't drawn: on the web, outside the worktree, in a chat's worktree without a copy the hub kept, or
    /// a copy of a kind this build doesn't know.
    pub(super) fn source(&self, uri: &str, kept: &[LinkedImage]) -> Option<Source> {
        if uri.starts_with("data:") {
            return Some(Source::Embedded(uri.to_string()));
        }
        match self {
            ReadFrom::Chat(session) => {
                let image = kept.iter().find(|image| image.address == uri)?;
                let (session, id) = (session.clone(), image.attachment.id.clone());
                let media_type = image.attachment.media_type;
                if media_type.is_video() {
                    Some(Source::Video { session, id })
                } else {
                    media_type.is_image().then_some(Source::Kept { session, id })
                }
            }
            ReadFrom::Worktree { workspace, folder } => {
                Some(Source::Worktree { workspace: workspace.clone(), path: in_worktree(folder, uri)? })
            }
        }
    }
}

/// The path in the worktree that an address in a file in `folder` names. One that starts with `/` is from the
/// worktree's top, as the page of a repository's host reads it. `None` if it's on the web, or above the worktree.
pub(super) fn in_worktree(folder: &str, address: &str) -> Option<String> {
    let path = LinkedImage::path(address)?;
    let (from, path) = match path.strip_prefix('/') {
        Some(from_the_top) => ("", from_the_top),
        None => (folder, path.as_str()),
    };
    let mut parts = Vec::new();
    for part in from.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// If it's written as base64, as an image has to be.
pub(super) fn embedded(uri: &str) -> Option<Vec<u8>> {
    let (meta, base64) = uri.strip_prefix("data:")?.split_once(',')?;
    meta.ends_with(";base64").then(|| AttachmentBytes::from_base64(base64)).flatten().map(AttachmentBytes::into_vec)
}

#[cfg(test)]
mod tests {
    use protocol::attachment::{Attachment, MediaType};
    use protocol::event::LinkedImage;
    use protocol::model::{AttachmentId, SessionId, WorkspaceId};

    use super::{ReadFrom, Source, embedded, in_worktree};

    fn chat() -> ReadFrom {
        ReadFrom::Chat(SessionId::from("s1".to_string()))
    }

    fn kept(address: &str, name: &str, media_type: MediaType) -> [LinkedImage; 1] {
        let attachment =
            Attachment { id: AttachmentId::from("a1".to_string()), name: name.into(), media_type, size_bytes: 3 };
        [LinkedImage { address: address.into(), attachment }]
    }

    #[test]
    fn an_image_in_the_workspace_is_the_copy_its_text_names_by_the_address_it_gives() {
        let kept = kept("docs/a%20shot.png", "shot.png", MediaType::Png);
        let copy =
            Source::Kept { session: SessionId::from("s1".to_string()), id: AttachmentId::from("a1".to_string()) };

        assert_eq!(chat().source("docs/a%20shot.png", &kept), Some(copy));
        assert_eq!(chat().source("docs/a shot.png", &kept), None, "only by the address as the text gives it");
        assert_eq!(chat().source("docs/other.png", &kept), None, "one with no copy isn't drawn");
    }

    /// A copy of a kind this build doesn't know isn't read, since a newer hub may keep something big, such as a video
    /// it has a new kind for.
    #[test]
    fn a_copy_of_a_kind_this_build_doesn_t_know_isn_t_read() {
        assert_eq!(chat().source("clip.mkv", &kept("clip.mkv", "clip.mkv", MediaType::Unknown)), None);
    }

    #[test]
    fn an_image_written_into_the_text_is_its_own_bytes_and_one_on_the_web_isnt_drawn() {
        assert_eq!(embedded("data:image/png;base64,R0lGODlh"), Some(b"GIF89a".to_vec()));
        assert_eq!(embedded("data:image/svg+xml,<svg/>"), None);
        assert_eq!(chat().source("https://example.com/shot.png", &[]), None);
        assert_eq!(chat().source("", &[]), None);
    }

    #[test]
    fn a_file_s_image_is_read_from_beside_it_or_from_the_worktree_s_top() {
        let file = ReadFrom::Worktree { workspace: WorkspaceId::from("w1".to_string()), folder: "docs/spec".into() };
        let at =
            |path: &str| Some(Source::Worktree { workspace: WorkspaceId::from("w1".to_string()), path: path.into() });

        assert_eq!(file.source("screens/a%20shot.png", &[]), at("docs/spec/screens/a shot.png"), "decoded");
        assert_eq!(file.source("./shot.png", &[]), at("docs/spec/shot.png"));
        assert_eq!(file.source("../../shot.png", &[]), at("shot.png"));
        assert_eq!(file.source("/site/shot.png", &[]), at("site/shot.png"), "from the top");
        assert_eq!(file.source("https://example.com/shot.png", &[]), None);
        assert!(matches!(file.source("data:image/png;base64,R0lGODlh", &[]), Some(Source::Embedded(_))));
    }

    #[test]
    fn nothing_above_the_worktree_is_read() {
        assert_eq!(in_worktree("docs", "../../secret.png"), None);
        assert_eq!(in_worktree("", "../secret.png"), None);
        assert_eq!(in_worktree("docs", "/../secret.png"), None);
        assert_eq!(in_worktree("docs", ".."), None, "nor the worktree itself");
        assert_eq!(in_worktree("", "shot.png").as_deref(), Some("shot.png"), "a file at the top");
    }
}
