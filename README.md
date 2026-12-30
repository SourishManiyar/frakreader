<img src="assets/logo.png" alt="" width="96">

# frakreader

**An app for reading papers.**

frakreader shows you the theorem, equation or paper behind every reference, even in PDFs without links. It is for
Linux, small and fast, and made for papers in mathematics.

![A paper in frakreader. The cursor rests on a reference, and the result that it names is shown beside it.](assets/screenshot.png)

## What it does

- **See it without going there.** Rest on "Theorem 3.2", "(4.1)" or "[12]" and read it on the spot. A right click
  keeps it open while you read on.
- **It works in papers without links.** frakreader finds the references by itself, and mends links of old arXiv
  papers that lead to the wrong place. What it has worked out says "Inferred", and can be put right.
- **What does this theorem rest on?** The lemmas, formulas and papers that a proof names, as a list or a graph,
  and the other way round: where a result is used.
- **An outline, also where the PDF brings none.** frakreader makes one from the headings. Change it and save it into
  the PDF.

And also: highlights in five colours that other readers show; pinned results beside the page; a dark mode that
spares the eyes and keeps colours; two papers side by side; almost everything by keyboard; back to where you were after
each jump. Cited papers can be searched for on arXiv, Google Scholar and zbMATH.

**Light and private:** about 28 MB installed. No account, no advertising, and nothing is sent: it never goes online
by itself. Your PDF is changed only when you ask for it.

## Install it

You need a 64-bit PC with Linux from about 2020 or later (glibc 2.28) and a desktop with Wayland or X11. The files are on
the page of the [latest release](https://github.com/SourishManiyar/frakreader/releases).

**AppImage,** one file that runs without installing:

```bash
chmod +x frakreader-0.9-x86_64.AppImage
./frakreader-0.9-x86_64.AppImage
```

If it says that FUSE is missing, install `fuse3`, or start it with `APPIMAGE_EXTRACT_AND_RUN=1` in front.

**Debian, Ubuntu and relatives:**

```bash
sudo apt install ./frakreader_0.9_amd64.deb
```

**Any other system,** for you alone and without root:

```bash
tar xf frakreader-0.9-x86_64.tar.gz
frakreader-0.9-x86_64/install.sh
```

`uninstall.sh` beside it removes it again.

**From source,** with [Rust](https://rustup.rs) 1.100 or later, a C compiler, `pkg-config`, `curl` and the files for
developing with `libdbus`:

```bash
sudo apt install build-essential pkg-config libdbus-1-dev curl git
git clone https://github.com/SourishManiyar/frakreader.git
cd frakreader
packaging/linux/pdfium.sh
cargo build --release
packaging/linux/stage.sh staged
packaging/linux/install.sh --from staged
```

`pdfium.sh` downloads PDFium, which draws the pages, and compares it with a known sum.

## What it does not do

- Scans without text. Reading them with OCR is planned.
- Notes, forms and signatures.
- Windows and macOS.
- Screen readers cannot use it yet.

References are found by rules, and rules can be wrong.

## When something goes wrong

Please [report it](https://github.com/SourishManiyar/frakreader/issues). Say what you did, and add the line that the
settings show under "About". It holds the version and your kind of desktop, and nothing about your papers. Do not add a
paper that others must not see: its number on arXiv is best, if it has one.

What you save in frakreader is in `~/.local/share/frakreader`: highlights, corrections, open tabs and settings. Nothing removes that
folder but you.

## Contributors

- [SourishManiyar](https://github.com/SourishManiyar)
- [Claude](https://claude.com/claude-code), by Anthropic

## License

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you choose. Pages are drawn by [PDFium](https://pdfium.googlesource.com/pdfium/),
and the window by [Iced](https://iced.rs). The licenses of all parts come with each package.
