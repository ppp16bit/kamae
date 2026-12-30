<p align="center">
  <img src="docs/kamae.svg" width="100%" alt="Kamae: a 3D mannequin for posing and exporting drawing references">
</p>

<p align="center">
  <img src="https://img.shields.io/badge/version-0.1-3b74b9?style=flat-square" alt="Version 0.1">
  <img src="https://img.shields.io/badge/Rust-1.95%2B-b7410e?style=flat-square" alt="Rust 1.95 or newer">
  <img src="https://img.shields.io/badge/Linux-X11%20%7C%20Wayland-4a4d55?style=flat-square" alt="Linux on X11 or Wayland">
</p>

**Kamae** (構え, Japanese for "stance" or "guard") is a 3D mannequin for people who draw. Drag the body into a pose, choose the camera and the light, and take the finished image to your drawing app.

It is a native application, made to stay open next to the canvas you are drawing on: the screen is only redrawn when something changes.

<p align="center">
  <img src="docs/window.webp" width="100%" alt="The Kamae window with the mannequin in a heroic pose and a note pinned to its chest">
</p>

> The interface is currently in Portuguese. Where it helps, this page gives the on-screen label in parentheses.

## Contents

- [Features](#features)
- [Installation](#installation)
- [Getting started](#getting-started)
- [Shortcuts](#shortcuts)
- [Exporting](#exporting)
- [Architecture](#architecture)
- [Development](#development)
- [Project status](#project-status)

## Features

### Posing is dragging

<table>
  <tr>
    <td width="50%"><img src="docs/drag.svg" alt="The cursor drags the hand and the whole arm follows"></td>
    <td width="50%"><img src="docs/sun.svg" alt="The sun circles the mannequin and the shadows follow"></td>
  </tr>
  <tr>
    <td><b>Pull the hand and the arm follows.</b> Inverse kinematics solves elbows and knees within the limits of each joint. Rings give fine control, and up close the fingers move too.</td>
    <td><b>The sun is an object in the scene.</b> Drag the sphere to change the light, or pull the tip of the shadow to where you want it. Shadows on the floor and on the body switch on and off separately.</td>
  </tr>
</table>

### 54 built-in poses

Standing, sitting, lying down, action, fighting and emotion. One click applies a pose, and from there it is yours to adjust.

<p align="center">
  <img src="docs/poses.webp" width="100%" alt="The 54 built-in Kamae poses">
</p>

### Six display styles

From solid clay volumes to a light sketch you can draw over. Line width and color are adjustable, and each mannequin can have its own colors.

<p align="center">
  <img src="docs/styles.webp" width="100%" alt="The same pose in the Clay, Outline, Construction, Atari, Blocks and Silhouette styles">
</p>

### Scenes with objects and notes

<p align="center">
  <img src="docs/scene.webp" width="100%" alt="Two mannequins fighting, with a sphere, a box and notes pinned to the bodies">
</p>

- **Up to eight mannequins** in the same scene, each with its own proportions.
- **Geometric objects:** box, sphere, cylinder, cone, pyramid, ramp and ring. They can be attached to one hand or both and, once attached, rest against the body and the floor without passing through (arms are not covered yet).
- **Notes in 3D space:** pinned to the body, an object or the floor, they move and turn with it. They can also float freely.
- **Reference image** beside, behind or over the mannequin. It never appears in the export.
- **Adjustable proportions** for the head, torso, shoulders, hips, arms, hands, legs and feet.

## Installation

For now, Kamae is built from source. You need:

- [Rust](https://rustup.rs) 1.95 or newer;
- a graphics driver with Vulkan or OpenGL;
- on Linux, `xdg-desktop-portal` with the backend for your desktop, used by the open and save dialogs.

```bash
git clone https://github.com/ppp16bit/kamae.git
cd kamae
cargo build --release
./target/release/kamae
```

To add Kamae to the Linux application menu:

```bash
install -Dm755 target/release/kamae ~/.local/bin/kamae
install -Dm644 assets/kamae.desktop ~/.local/share/applications/kamae.desktop
```

The menu entry expects `~/.local/bin` to be in your `PATH`.

## Getting started

1. Pick one of the **built-in poses** (*Poses prontas*) in the right-hand panel.
2. Drag **hands and feet** to move the limbs. Drag other parts to turn them, and the pelvis to move the body.
3. Drag the **background** to orbit the camera, and scroll to zoom.
4. Press <kbd>L</kbd> and drag the **sun** until the light looks right.
5. Press <kbd>Ctrl</kbd>+<kbd>C</kbd> and paste the image into your drawing app, or open the **Export** tab (*Exportar*).

The **?** button in the top bar opens the full help.

## Shortcuts

| Key | Action |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Z</kbd> | Undo and redo |
| <kbd>Ctrl</kbd>+<kbd>C</kbd> | Copy the image as shown on screen |
| <kbd>Ctrl</kbd>+<kbd>V</kbd> | Paste a reference image |
| <kbd>Ctrl</kbd>+<kbd>S</kbd> / <kbd>Ctrl</kbd>+<kbd>O</kbd> | Save and open a pose |
| <kbd>Ctrl</kbd>+<kbd>D</kbd> / <kbd>Delete</kbd> | Duplicate and remove |
| <kbd>M</kbd> | Mirror the pose |
| <kbd>N</kbd> | Add a note |
| <kbd>L</kbd> | Show the sun |
| <kbd>F</kbd> | Frame the selected part |
| <kbd>1</kbd> <kbd>2</kbd> <kbd>3</kbd> <kbd>4</kbd> | Front, 3/4, side and back views |
| <kbd>0</kbd> | Reset the camera |
| <kbd>Tab</kbd> | Hide or show the panels |
| <kbd>Esc</kbd> | Cancel the current drag |

| Mouse | Action |
| --- | --- |
| Drag the background, or right button | Orbit the camera |
| <kbd>Space</kbd> or <kbd>Shift</kbd> + drag, or middle button | Pan the camera |
| Wheel | Zoom toward the cursor |
| Wheel while dragging | Move the part closer or farther away |

## Exporting

The same pose can be exported in up to six versions, all with the same framing, so they line up as layers.

<p align="center">
  <img src="docs/versions.webp" width="100%" alt="The same pose as shown on screen, shaded, and as skeleton, depth, normal and edge maps">
</p>

- PNG with a **transparent** or colored background.
- Preset sizes (portrait, square, landscape, screen and A4 at 300 dpi) or any size you type.
- Notes in the image are optional.
- No file is ever overwritten: a repeated name gets a number.

Scenes are saved as versioned **JSON**. Files from earlier versions still open.

## Architecture

The core knows nothing about the graphics card or the interface, so it can be tested on its own. Exporting uses the same render path as the screen.

```mermaid
flowchart LR
    ui["ui and app<br>panels, gestures, shortcuts"] --> core["core<br>skeleton, poses, IK,<br>camera, light, document"]
    ui --> render["render<br>offscreen scene"]
    body["mannequin, shapes<br>geometry"] --> core
    render --> body
    render --> screen["window"]
    render --> export["PNG and clipboard"]
```

| Path | Responsibility |
| --- | --- |
| `src/core/` | Skeleton, joint limits, inverse kinematics, poses, collision, camera, light and file format |
| `src/mannequin.rs`, `src/shapes.rs` | Mannequin and object geometry |
| `src/lettering.rs`, `src/annotation.rs` | Note text turned into geometry |
| `src/render/` | Scene rendering, shaders and image tests |
| `src/ui/`, `src/app/` | Window, panels, handles and shortcuts |
| `src/export.rs`, `src/files.rs`, `src/worker.rs` | PNG, files and background jobs |

## Development

```bash
cargo fmt --check
cargo clippy --all-targets
cargo test
```

The tests in `src/render/` draw real images and need a working graphics driver.

## Project status

Kamae is at version 0.1.

| Environment | Status |
| --- | --- |
| Linux on X11 | Tested |
| Linux on Wayland | Built with support, not tested yet |
| Windows | Nothing known to prevent it, not tested yet |
