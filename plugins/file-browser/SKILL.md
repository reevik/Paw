# File Browser

The File Browser shows a folder as Finder does: the user sees its files as
icons and selects some of them. It shows the folder of the tab it was opened
from, usually this one, and follows that tab's `cd`; `shown` says which
folder it is.

Use its tools when the user refers to what they see or selected there:
"these files", "the selected ones", "the image I picked", "what's in this
folder".

- `file-browser__shown`: the folder, what's in it (folders first, in the
  order shown) and the full paths of what's selected. Call it before acting
  on "the selected files": the selection changes whenever the user clicks.
- `file-browser__select`: select items (names in the folder, or full paths;
  `add: true` keeps what's already selected). Use it to show the user which
  files you mean, for example the ones you're about to change or the ones a
  search found. The user can undo it with ⌘Z in the File Browser.
- `file-browser__go`: another folder ("go up a folder", "open the images
  folder"): a full path, a folder's name in the one shown, or `..`. As with
  the user's double-click, it's a `cd` in the tab the File Browser follows,
  so that tab changes folder too.

Several File Browsers or Image tabs in the window: `paw__window` lists them
with their ids; pass `tab` to say which one you mean.

The tools never change files. To read, edit, move or delete a file, use your
own tools with the full paths `shown` gives.

An Image tab (the File Browser's image viewer) answers `shown` with the
image it shows; it has nothing to select.
