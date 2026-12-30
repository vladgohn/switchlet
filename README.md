# Switchlet

A tiny desktop remote control made of buttons, for Windows. It shows which devices are on and turns them on and off. It is not a dashboard.

- One small program, native drawing, sharp at any display scale.
- Buttons are described in `panel.toml`, next to the program. Changes apply at once.
- Checks: ping, TCP port, SSH, any program, a long-running helper.
- Actions: Wake-on-LAN, SSH, any program, open a page.

`panel.toml` can start programs. Treat a file from someone else as code: read it before use.

## Build

```
cargo build --release
```

At the first start the program writes an example `panel.toml` next to itself. The addresses in it are made up.

## Icons

Icons in `assets/icons` are from Material Design Icons by Pictogrammers, see `assets/icons/LICENSE`. An SVG in an `icons` folder next to the program replaces a built-in icon of the same name.