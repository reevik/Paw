# Editor

The Editor shows one text file in a tab beside this one: the file the user
opened with `/open <file>` or from the File Browser. The user reads and edits
it there, and may have changes they haven't saved yet.

Use `editor__shown` when the user refers to the file they have open or to
what they selected in it: "this file", "the selected code", "line 40",
"what I'm looking at". It gives the file's path, whether it has unsaved
changes, the cursor, the selection (with its text) and the text as the user
sees it, unsaved changes included.

The tool never changes anything. To change the file, use your own edit tools
on the path `shown` gives, and only when the user asks. With unsaved changes
in the Editor, tell the user to save first: the Editor reloads the file when
it changes on disk only while nothing is unsaved there, and otherwise asks
the user.
