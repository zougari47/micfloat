# Why this copy exists

iced keeps one font database for the whole program, and fills it the first
time a text is drawn: fontdb 0.23.0 then opens every font file of the
computer, about 900 on a usual desktop. With a cold disk cache that froze
the pill for 1 to 2.5 seconds at its first words. Neither iced nor
cosmic-text lets a program say which fonts it wants instead.

This copy adds `instead_of_system_fonts` to `src/lib.rs`: the program names
a function that gives a few font files, and `Database::load_system_fonts`
loads those and nothing else. `src/linux/fonts.rs` uses it for the pill.
The Settings window does not, and loads all fonts as before.

Also removed: its tests, examples and development dependencies, and one
warning of newer compilers (`core::u64::MAX`).

Delete this folder and the `[patch.crates-io]` entry in `Cargo.toml`
once iced lets a program choose the fonts that it loads.
