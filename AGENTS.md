# For AI agents

The user gave you this link to get Switchlet onto their Windows PC, or to change their panel.

Read [skills/switchlet-setup/SKILL.md](skills/switchlet-setup/SKILL.md) and follow it:
<https://raw.githubusercontent.com/vladgohn/switchlet/main/skills/switchlet-setup/SKILL.md>

Do not build from source, a ready program is in the releases. Do not send the user to a manual.

## Working on the code

- `cargo test` runs all tests, `cargo build --release` builds the program. Windows only.
- Remote control, not a dashboard: no graphs, clocks, weather or button store.
- All text on the panel is as short as possible.
- No real addresses in the repository. Use 192.0.2.x and 00-00-5E-00-53-xx.
