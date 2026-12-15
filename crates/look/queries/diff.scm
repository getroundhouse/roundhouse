; tree-sitter-diff's default query calls additions strings and deletions keywords.
[(addition) (new_file)] @diff.plus
[(deletion) (old_file)] @diff.minus

(command) @variable.builtin
(commit) @constant
(location) @attribute
