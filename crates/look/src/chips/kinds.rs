use crate::named::named;

named! {
    /// What a chip names, which its mark and what it shows of its name follow.
    ChipKind {
        /// A file, by its path, such as a call's file.
        File,
        /// A folder, by its path, such as where a search looked.
        Folder,
        /// A subagent, by its kind or what it's for, such as `Explore`.
        Subagent,
        /// An MCP server a tool is from, such as `github`.
        Server,
        /// A site, by its address's host, such as what a fetch read.
        Site,
        /// A proposal, by its title, such as the one a call made.
        Proposal,
        /// An issue on GitHub, by its number, such as `#1021`.
        Issue,
        /// A pull request on GitHub, by its number.
        PullRequest,
        /// A workspace or a chat, by its title, with the mark the sidebar and a chat's tab show.
        WorkspaceOrChat,
    }
}

impl ChipKind {
    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 1] {
        [format!("{self:?}")]
    }
}
