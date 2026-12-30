<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/switchlet-white.svg">
  <img src="assets/switchlet.svg" width="96" alt="Switchlet icon">
</picture>

# Switchlet

Turn your PCs, NAS and other home devices on and off from one small panel on the Windows desktop.

![Switchlet panel](assets/panel.png)

My panel: TURBO is a PC, MINI a Mac, MEGA a NAS, NANO a TV, DR a render service. Next to them an Xbox and its gamepad. The names are yours to choose.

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

## Use cases

- Wake a gaming PC from a laptop
- Shut down another computer without getting up
- See whether the NAS is running, and wake it
- Put a Mac mini to sleep from Windows
- Start and stop a service on a home or render server
- Replace a Rainmeter skin made for power buttons

## Setup

Give this to an AI agent that can run commands on your PC, for example Claude Code:

```
Set up https://github.com/vladgohn/switchlet for me
```

It installs the program, finds your devices, asks a few short questions and makes the buttons. Later just say "add my NAS" or "the TV has a new address".

AI agents: start with [AGENTS.md](AGENTS.md).

## What it can do

- Show whether a device is on: ping, TCP port, SSH command, any program
- Wake a device: Wake-on-LAN
- Shut down, sleep, start or stop something: SSH command or any program
- Protect a dangerous button with a second click

Works with Windows, Mac and Linux PCs, NAS, servers, Raspberry Pi and anything else that answers on the network or has a command.

## Facts

| | |
|---|---|
| Program | one 1.7 MB file, no installer |
| Memory | about 6 MB |
| CPU | about 0.2% of one core |
| Needs | Windows 10 or 11. No Rust, no .NET, no administrator rights |
| Network | no cloud, no account, no open port. It talks only to the devices you list |

Memory and CPU: measured on Windows 11 with 9 buttons and live checks. Programs that a button starts, such as SSH, are not included.

## What it cannot do

- Run on Mac or Linux. The panel is for Windows only
- Control phones and tablets
- Control a TV, a console or a lamp out of the box. It shows whether they are on, more needs a script for that device
- Show graphs, weather or a clock. It is a remote control, not a dashboard

## Without an agent

Download `switchlet.zip` from [Releases](https://github.com/vladgohn/switchlet/releases/latest), unpack, start `switchlet.exe`. It creates `devices.toml` (your devices) and `panel.toml` (the buttons) with examples. The format is described in [SKILL.md](skills/switchlet-setup/SKILL.md#config).

`panel.toml` can start programs. Do not use a file from a stranger without reading it.

## Status

Made for my own devices and shared as is. Need another device type? Open an issue. If there is interest, I may add it.

## Licence

[MIT](LICENSE). Icons: [Material Design Icons](https://pictogrammers.com/library/mdi/) by Pictogrammers, [licence](assets/icons/LICENSE).
