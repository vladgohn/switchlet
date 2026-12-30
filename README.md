<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/switchlet-white.svg">
  <img src="assets/switchlet.svg" width="96" alt="Switchlet icon">
</picture>

# Switchlet

Turn your PCs, NAS and other home devices on and off from one small panel on the Windows desktop.

![Switchlet panel](assets/panel.png)

## Problem

Every device has its own app, remote or command. To wake a PC, put a Mac to sleep or check whether the NAS is on, you open a different tool each time.

## Solution

One button per device. The colour shows the state, a click changes it.

| Colour | Meaning |
|---|---|
| Grey | off |
| Green | on |
| Amber | wait |
| Red | failed, hover to see why |

## What it can do

- Check a device: ping, TCP port, SSH command, any program
- Wake a device: Wake-on-LAN
- Shut down, sleep, start or stop something: SSH command or any program
- Protect a dangerous button with a second click

Works with anything that answers on the network or has a command: Windows, Mac or Linux PC, NAS, server, Raspberry Pi.

## What it cannot do

- Run on Mac or Linux. The panel is for Windows only
- Find devices by itself. You write their addresses into a file
- Control phones and tablets
- Control a TV or a console by itself. That needs a separate script, not included
- Show graphs, weather or a clock. It is a remote control, not a dashboard

## Setup

There is no ready download yet. Install [Rust](https://rustup.rs), then:

```
cargo build --release
```

Start `target\release\switchlet.exe`. It creates two files next to itself, with example devices and made-up addresses. Replace them with yours.

`devices.toml`: what you have

```toml
[nas]
ip = "192.0.2.10"
mac = "00-00-5E-00-53-01"
ssh = "user@nas"
```

`panel.toml`: what the buttons do

```toml
columns = [78]

[[button]]
id = "nas"
at = [1, 1]
icon = "nas"
label = "NAS"
check = { ping = ["{nas.ip}"] }
on = { wake_on_lan = ["{nas.mac}"] }
off = { ssh = "{nas.ssh}", command = "sudo poweroff" }
```

Save, and the panel updates in a few seconds. SSH must work with a key, without a password.

`panel.toml` can start programs. Do not use a file from a stranger without reading it.

## Status

Made for my own devices and shared as is. Need another device type? Open an issue. If there is interest, I may add it.

## Icons

[Material Design Icons](https://pictogrammers.com/library/mdi/) by Pictogrammers, [licence](assets/icons/LICENSE).
