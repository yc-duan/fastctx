# Checks of the terminal interface

What the terminal interface (`fastctx ui`, `crates/fastctx-tui`) shows is
checked against things no one wrote case by case: the World it reads, the
real program in real terminals, and the hosts' own records. These tools do
the comparing; what each found is in the project's notes.

- `drive.sh` plays a script of keys (`screens/`) against a development
  World with the script driver (`examples/drive.rs`): the same app loop and
  the real World, keys from the script, each `shot` kept as text, cells
  (`.json`) and a picture (`render_cells.py`, Windows fonts).
- `matrix.sh` plays `screens/m0-zh.txt` and `m0-en.txt` across themes,
  colour depths, sizes and languages; `lint_cells.py` checks every screen
  for text that cannot be told from its ground, wide characters cut or
  written over, empty screens and words of failure.
- `conpty_drive.py` plays a script against the real program in a Windows
  pseudo console (ConPTY, what Windows Terminal draws from), reading the
  screen back with pyte; `agree.py` compares its shots with the script
  driver's, times and live readings masked. Both also check what the raw
  stream says of the ground asked for and given back, the alternate screen
  and the cursor.
- `linux.sh` runs the real program on Linux in tmux (`tmux_drive.py`), with
  256 and 24-bit colour and over ssh, on a node it joins to a network and
  takes off again; `ans_cells.py` turns tmux's captures into cells.
- The clipboard reader (`kit/clipboard.rs`): `clip_pictures.py` writes the
  pictures a clipboard holds (a PNG with bytes after its end, the bitmaps
  Windows hands over, a JPEG) and what each must come out as;
  `clip_check.py` compares a kept picture with that, pixel by pixel. The
  script driver's `clippicture` step puts one on the clipboard it reads in
  place of the user's. On Windows `clip_set.ps1` puts one on the real
  clipboard of the session it runs in, for `conpty_drive.py` to take with
  Alt+V: in session 0 (a service's), whose clipboard is not the desktop's.
  `clip_linux.sh` runs `examples/clip_probe.rs` against a private Xvfb and
  a headless sway.
- `transcript_agree.py` compares every conversation's layout
  (`examples/transcript_text.rs`) with the host's own record of it.

`montage.py` lays a run's pictures side by side to look over at once.
