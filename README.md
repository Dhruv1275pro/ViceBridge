# ViceBridge

**Xbox Series → Windows D3D12 compatibility layer (AURA / larp fork)** with legacy D3D12 fallbacks targeting **Windows**, **macOS Apple Silicon (Wine + D3DMetal)**, and **Linux (Wine / Proton + VKD3D-Proton)**.

> **Status:** Highly Experimental / Untested.  
> Runtime behavior is unverified and requires real-world testing—titles may fail to boot, render incorrectly, or crash.  
> ViceBridge does not include any game files, copyrighted assets, or third-party proprietary DLLs. You must supply your own legally obtained title files.

---

## Why ViceBridge?

Upstream AURA / `larp` relies on newer Direct3D 12 features such as **Enhanced Barriers**, `ID3D12Device10`, and `ID3D12GraphicsCommandList7`. While those are supported on modern native Windows drivers, Wine-based translation layers like **D3DMetal** (macOS) and **VKD3D-Proton** (Linux)—or older D3D12 setups—can lack them or hit edge-case hangs.

**ViceBridge** adds runtime detection and legacy D3D12 fallback paths to make the layer testable across Windows, macOS (Wine + D3DMetal), and Linux (Wine / Proton).

---

## Key Changes from Upstream (AURA / larp)

* **Enhanced Barriers Bypass & Legacy Fallback:** Detects missing `ID3D12Device10` / `ID3D12GraphicsCommandList7` support, logs a warning, and falls back to legacy `ResourceBarrier` transitions.
* **Legacy Resource Creation:** Adds `CreateCommittedResource` and `CreatePlacedResource` fallback paths where newer D3D12.10+ creation APIs (`CreateCommittedResource3` / `CreatePlacedResource2`) are unavailable.
* **Cross-Platform Crate Isolation:** Guards Windows-specific bindings with `cfg(windows)` where appropriate so non-GPU crates can build and run unit tests natively on macOS.
* **Upstream AURA Base:** Retains upstream ray-tracing workarounds and VRAM pinning behavior.

---

## Target Platforms (Untested / Requires Testing)

| Platform | Translation Layer | Status |
|---|---|---|
| **Windows 10/11 (x64)** | Native D3D12 | Untested runtime — builds/type-checks |
| **macOS (Apple Silicon)** | Wine + D3DMetal (GPTK) | Untested runtime — primary fallback target |
| **Linux (x64)** | Wine / Proton + VKD3D-Proton | Theoretically possible — untested |

---

## Requirements

* **Windows (Native):** Windows 10/11 (64-bit, x86-64), DirectX 12 GPU, Rust (`x86_64-pc-windows-msvc`).
* **macOS (Apple Silicon):** Apple Silicon Mac (M1 or newer), Rosetta 2, and **Wine** with **D3DMetal** (via Apple's Game Porting Toolkit or a Wine frontend such as Sikarugir, Mythic, or Heroic).
* **Linux:** **Wine** or **Proton** with **VKD3D-Proton** (Vulkan 1.3+ capable GPU and up-to-date Mesa/NVIDIA drivers).

---

## Building

### Windows (`x86_64-pc-windows-msvc`)
```bash
git clone https://github.com/Dhruv1275pro/ViceBridge.git
cd ViceBridge
cargo build --release -p larp --target x86_64-pc-windows-msvc
```


## Credits & License

ViceBridge is built with assistance from **Google Gemini** and **Antigravity** for code analysis, refactoring, and legacy D3D12 fallback implementation.

### Upstream Lineage & Community Projects
* **[nogueiraaaabb/aura](https://github.com/nogueiraaaabb/aura)** — Direct fork base (software ray-tracing workarounds, VRAM pinning, pacing, and crash fixes).
* **[larpcity/larp](https://github.com/larpcity/larp)** — Original upstream base (`larp` 1.3.0 and v1.3.1-rc.2 render-target residency fix).
* **Fall3D2/Larp-Fall (v3.0.0)** — Ambient interior lighting without RT and frame generation integration (via AURA).
* **MrEikka / jaxe** — Origin of the frame generation code (via AURA).
* **port-gellhorn** — CPU instruction patches and audio decode thread (via AURA).
* **ka1qux/clancy-larp, skuza-oss/vodka, Androtim/MiniXS, shadder6/SHADDER, SpaYco/OceanDrive, gamingwithhomie69/larpcity** — Reference projects studied upstream for pacing, memory, and GPU fixes.

### License
ViceBridge is licensed under **GPL-3.0-or-later**, matching AURA and upstream `larp`. See `LICENSE` for full terms.
