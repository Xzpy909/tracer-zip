<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/tracer-zip-logo-dark.svg">
    <img src="assets/tracer-zip-logo-light.svg" alt="Tracer Zip" width="480">
  </picture>
</p>

# Tracer Zip
 
A fast file manager for archives, written in Rust, that needs little memory.
 
## Status
 
The file manager works: browsing folders and archives, extracting, testing, and renaming and deleting
files on the disk. It also makes new TAF and ZIP archives, with passwords and recovery data for TAF,
and repairs damaged TAF archives that have recovery data. Changing archives and the other formats come
later. The rest of this page describes the plan.
 
`cargo run --release` starts it, and `cargo run --release -- album.zip` opens an archive. It needs
Rust 1.92.
 
## What it will do
 
- Browse the files and folders on your computer, and open archives as if they were folders.
- Unpack whole archives, or only the files that you select.
- Make new archives, with a choice of compression profiles from very fast to as small as possible.
- Add, delete and rename files in existing archives, if the format allows it.
- Open a file from an archive without unpacking the rest, as far as the format allows it.
- Test archives for damage.
- Open TAF, ZIP, 7z and RAR archives that have a password.
- Open archives that are split into several files, from any of them.
- Work in the background: the window stays usable, and every task shows its progress and can be
  stopped.
- Take files that you drag into the window.
 
## In the menu of the Explorer
 
The installer for Windows adds "Tracer Zip" to the menu that opens with a right click on files, folders
and archives. In Windows 11, it is under "Show more options". `menu/` has the small library that does this.
 
## TAF archives in Windows

The installer makes Tracer Zip the program for `.taf` files, so a double click opens them. They have the
icon of [taf-tracer](https://github.com/Xzpy909/taf-tracer).

## Updates
 
Once a day, Tracer Zip asks GitHub whether there is a newer version. It downloads the update, checks its
signature, and asks before it installs anything. A click on the version at the bottom left changes this
or turns it off. Nothing about you or your files is sent. A copy that was not installed with the
installer only tells you that there is a new version.
 
If a `.taf` archive is too new to open, Tracer Zip says so and offers to look for an update.
 
`packaging/update/README.md` says how releases are made.
 
## Formats
 
| Format | Open | Make |
|---|---|---|
| Tracer Archive Format (`.taf`) | yes | yes |
| ZIP | yes | yes |
| 7z | yes | no |
| tar, also as `.tar.gz` and `.tar.xz` | yes | yes |
| `.tar.bz2` and `.tar.zst` | yes | no |
| gzip and xz | yes | yes |
| bzip2 and Zstandard | yes | no |
| RAR | yes | no |
 
`.taf` is our own format, made for storage. To send files to other people, use ZIP or another common
format, because they need Tracer Zip or another program with our library to open a `.taf` file.
 
## How it is built
 
This repository holds only the program: the window, the file manager and the tasks. The work on
archives is done by two libraries, which other programs can use too:
 
- [taf-tracer](https://github.com/Xzpy909/taf-tracer) for `.taf` files
- [archive-tracer](https://github.com/Xzpy909/archive-tracer) for all other formats
 
The user interface is made with [iced](https://github.com/iced-rs/iced), a GUI library for Rust.
It needs no web browser inside the program, which helps to keep memory use low. The processor draws
the window, and not the graphics card, because that needs far less memory too. The program is planned
for Windows, macOS and Linux.
 
## Memory
 
Low memory use is a goal from the start, and it will be measured for each release:
 
- Archives are read and written in parts, and never loaded as a whole.
- Folders and archives with very many files only draw the rows that are visible.
- The strongest compression profiles need more memory. The program will show how much before it starts.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT), at your option.

If you pass on Tracer Zip, please give credit: keep the copyright line and the text of the license that
you chose. With the Apache License, [NOTICE](NOTICE) belongs to it too. It also says which work of others
is in Tracer Zip. The installer adds it as `Notice.txt`, and all licenses as `Licenses.txt`.
