**An app for reading papers.** frakreader shows you the theorem, equation or paper behind every reference, even in PDFs
without links.

**This is a version for trying out.** So far one person has used it, on one computer. Keep copies of papers that
you save highlights or outlines into.

## Which file

| File | For |
|---|---|
| `frakreader-0.9-x86_64.AppImage` | Any Linux from about 2020 on. Make it executable and start it |
| `frakreader_0.9_amd64.deb` | Debian, Ubuntu and relatives: `sudo apt install ./frakreader_0.9_amd64.deb` |
| `frakreader-0.9-x86_64.tar.gz` | Any system, for you alone: unpack it and run `install.sh` |
| `SHA256SUMS` | To check what you have downloaded: `sha256sum --check --ignore-missing SHA256SUMS` |

Each was installed and started on Ubuntu 22.04, 24.04 and 26.04, Debian 12 and 13, Fedora, openSUSE Tumbleweed and Arch, without a graphics card,
and drew the same page on all of them (the `.deb` on the first five).

## Not tried yet

- **Graphics of NVIDIA and AMD.** It was made on Intel graphics.
- **Desktops other than GNOME,** such as KDE, and a real session of X11. It was started with X11 only inside another desktop.
- Processors other than those of 64-bit PCs. There are no files for ARM.
- Screen readers cannot use it.

## If something goes wrong

[Report it](https://github.com/SourishManiyar/frakreader/issues), with what you did and the line that the settings show under "About".
It says nothing about your papers.

## To remove it

- AppImage: delete the file.
- `.deb`: `sudo apt remove frakreader`
- Archive: run `uninstall.sh`, which is beside `install.sh`.

Your highlights, corrections and settings stay in `~/.local/share/frakreader`. Delete that folder if you do not want them.
