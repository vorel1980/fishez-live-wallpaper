# Fishez — Ultra-Lightweight 3D Aquarium Live Wallpaper for Windows 11

A standalone, **zero-dependency** native Win32 + DXGI 3D aquarium live wallpaper written in pure Rust (`~2.6 MB` binary, `~53 MB` RAM, and **0% CPU / 0% GPU** when automatically paused behind maximized or fullscreen apps).

## Highlights
- **True 3D Photorealistic Fish**: 5 distinct species (*Clownfish*, *Cardinal Tetra*, *Blue Tang*, *Angelfish*, and *Fantail Goldfish*) inflated into watertight 3D meshes with full 3D yaw/pitch/roll banking, lateral tail wave, animated jaws when eating, and overhead lighting.
- **Layered 3D Aquarium Environment**:
  - 1-point perspective 3D glass tank with live undulating top water surface, **dynamic wave-refracted overhead light rays (god-rays)**, and **dancing sand caustics**.
  - 5 tall, depth-sorted 3D rock formations & hollow swim-through archways/canyons with real 3D occlusion and collision avoidance.
  - 96 individual 3D-swaying & twisting sea-grass leaves rooted in the sandy floor, dual air-stone bubblers, and 2 animated snails (glass-climbing & rock-grazing).
- **Living Ecosystem & Personalities**:
  - **Species-authentic behavior + individual random personalities** (`forager`, `explorer`, `calm`), same-species schooling, and family bonding.
  - **Lightweight lifecycle**: gender (`Male`/`Female`), natural courtship & mating, newborn baby fry that grow smoothly into adults, aging, and clean disappearance at end of lifespan.
  - **Hunger & Glass Care**: left-click the desktop to drop sinking food pellets (satiety-aware, sickness if unfed for 2+ days, starvation after 7 days); drag the **magnetic cleaning pad** across the glass to scrub away slow-growing algae without selecting desktop icons.
- **Windows 11 24H2–26H2 & Multi-Monitor Ready**:
  - Dynamically loads `d3d11.dll` DXGI Flip-Model SwapChain behind `SHELLDLL_DefView` (with classic `WorkerW` fallback) and automatically adapts when monitors are connected, disconnected, or resized.
- **System Tray Controls** (right-click the fish icon in the taskbar tray):
  - **Display Mode**: *Desktop Live Wallpaper*, *Windowed Aquarium*, or *Fullscreen Aquarium* (`Esc` to return)
  - **Pause / Resume**, **Drop Fish Food**, **Restock Tank**
  - **Aquarium Themes**: *Planted Freshwater*, *Coral Reef*, *Midnight Aquarium*, *Minimal Dark (OLED)*
  - **Fish Count** (10 / 20 / 30 / 40) & **Battery / FPS** (15 / 24 / 30 / 60)
  - **Mouse Interaction**, **Auto-Pause When Covered**, and **Start with Windows**

## Quick Start
1. Download the standalone Windows 11 binary directly: **[fishez.exe](https://github.com/vorel1980/fishez-live-wallpaper/raw/main/fishez.exe)** (`~2.6 MB`, no installer or runtime needed) and double-click it to launch behind your desktop icons.
2. Left-click the desktop to feed the fish, or grab and drag the magnetic cleaner on the upper-right glass to scrub algae.
3. Right-click the orange fish icon in the system tray to customize display mode, theme, fish count, FPS, or autostart.

## Building from Source
Requires Rust (`cargo`, zero external crate dependencies):
```powershell
cargo build --release
copy target\release\fishez.exe fishez.exe
```
Run in a standalone preview window:
```powershell
.\fishez.exe --preview
```
