# ViceBridge

**Xbox Series → Windows D3D12 compatibility layer (AURA / larp fork)** with legacy D3D12 fallbacks targeting **Windows**, **macOS Apple Silicon (Wine + D3DMetal)**, and **Linux (Wine / Proton + VKD3D-Proton)**.

> **Status:** Experimental — active macOS (Wine + Rosetta 2 + D3DMetal) bring-up.  
> Core desktop/Windows and Linux runtimes remain unverified in this fork; macOS bring-up has reached live D3D12/D3DMetal overlay rendering and shader pipeline compilation, though menu/gameplay and audio are still in progress.  
> ViceBridge does not include any game files, copyrighted assets, or third-party proprietary DLLs. You must supply your own legally obtained title files.

---

## Why ViceBridge?

Upstream AURA / `larp` relies on newer Direct3D 12 features such as **Enhanced Barriers**, `ID3D12Device10`, and `ID3D12GraphicsCommandList7`. While those are supported on modern native Windows drivers, Wine-based translation layers like **D3DMetal** (macOS) and **VKD3D-Proton** (Linux)—or older D3D12 setups—can lack them or hit edge-case hangs.

**ViceBridge** adds runtime detection and legacy D3D12 fallback paths to make the layer testable across Windows, macOS (Wine + D3DMetal), and Linux (Wine / Proton).

---

## Key Changes from Upstream (AURA / larp)

* **Enhanced Barriers & `ID3D12Device10` Bypass:** Checks `EnhancedBarriersSupported` in addition to `QueryInterface::<ID3D12Device10>()` (preventing D3DMetal from calling stubbed `CreateCommittedResource3` / `CreatePlacedResource2`), falling back to legacy `ResourceBarrier`, `CreateCommittedResource`, and `CreatePlacedResource`.
* **Wine 7.7 / Rosetta 2 Memory & Fault Bypasses:** Emulates `MEM_RESERVE_PLACEHOLDER` and `VirtualAlloc`/`VirtualFree` placeholder split/coalesce operations (`0x8002`) in `xmem`, plus opt-in `LARP_WC_DEMAND=0` and `LARP_WRITE_WATCH=0` bypasses for macOS Wine/Rosetta 2 faults.
* **Lazy Pipeline Mode (`LARP_LAZY_PIPELINES=1`):** Opt-in switch to skip prewarming the ~50k–60k startup/listed pipeline queue and compile only pipelines actively requested by draws/dispatches.
* **Shader Profile Fallback (`host::compile`):** Falls back from `vs_5_1` / `ps_5_1` / `cs_5_1` to `*_5_0` and `*_4_0` if `D3DCompile` rejects SM 5.1 profiles (older Wine built-in `d3dcompiler_47`).
* **Cross-Platform Crate Isolation:** Guards Windows-specific bindings with `cfg(windows)` where appropriate so non-GPU crates can build and run unit tests natively on macOS.
* **Upstream AURA Base:** Retains upstream ray-tracing workarounds (`LARP_ALLOW_NO_RT`, `LARP_SOFT_RT`), CPU instruction patching, and VRAM pinning behavior.

---

## macOS Bring-Up Progress (Wine 7.7 + Rosetta 2 + D3DMetal)

Observed on Apple Silicon (MacBook Air 8 GB, macOS Darwin 27.0.0, Whisky `wine64` / Wine 7.7 + Rosetta 2 + D3DMetal):

### Working
* **PE Load & Import Binding:** Maps the Xbox Series title executable and title DLLs with `0` missing imports.
* **Memory & CPU Compatibility:** Passes early `System Init` via `xmem` legacy `MEM_RESERVE` + placeholder split/coalesce emulation, `LARP_WC_DEMAND=0`, `LARP_WRITE_WATCH=0`, and runtime instruction patches (`extrq`/`insertq`, `clzero`, `monitorx`/`mwaitx`).
* **D3D12 / D3DMetal Presentation & F10 UI:** Creates the D3D12 device (`AMD Compatibility Mode`, host DXR disabled via `LARP_ALLOW_NO_RT=1`), allocates host textures via legacy `CreateCommittedResource`/`CreatePlacedResource`, opens the swapchain, renders the live **F10 Settings overlay** with keyboard input, and presents at **60 fps (`16.7 ms/frame`)**.
* **On-Demand Draws (`LARP_LAZY_PIPELINES=1`):** Skipped the `~50,503`-pipeline upfront compile (which ran at ~150/min on 2 workers before stopping at `4500 / 50503`), reaching **`20 draws/frame`** with `0` dropped host pipelines and `~41–55%` Metal GPU utilization (~60°C CPU).

### In Progress / Known Limitations
* **Black Screen Behind F10 (`d3dcompiler_47` / `vs_5_1`):** Wine 7.7's built-in `d3dcompiler_47.dll` rejects `"vs_5_1"` / `"cs_5_1"` (`Unknown compilation target`), causing [`planes.rs`](crates/larp-gpu/src/planes.rs) (`present planes`) to drop the title's scene/UI planes (`0x80004001`) while only the CPU-drawn F10 menu displays. Installing Microsoft's native `d3dcompiler_47.dll` (`winetricks -q d3dcompiler_47` + `WINEDLLOVERRIDES="d3dcompiler_47=n,b"`) or testing the new `host::compile` SM `5_0`/`4_0` fallback is in progress.
* **Upfront Shader/PSO Compile Time & Cache Persistence:** Under Wine's ~10 GiB commit cap, commit-headroom throttling limits upfront compilation to 2 workers, and D3DMetal does not currently populate `cache/pipelines/` blobs via `GetCachedBlob`. `LARP_LAZY_PIPELINES=1` is recommended on low-RAM Apple Silicon setups.
* **Menu & 3D Gameplay:** Pending visible display pass output (`planes.rs`) to inspect the title's UI/menu and 3D scenes.
* **Audio (Muted):** Audio decoding initializes (`first packet decoded`), and standard WASAPI (`IAudioClient`) probes work on Wine 7.7, but `ISpatialAudioClient::IsAudioObjectFormatSupported` returns `E_NOTIMPL` (`0x80004001`), so playback runs muted until an `ISpatialAudioClient` → `IAudioClient` shim is added or Wine adds spatial audio support.

---

## Target Platforms

| Platform | Translation Layer | Status |
|---|---|---|
| **Windows 10/11 (x64)** | Native D3D12 | Untested runtime in this fork — CI builds & runs unit tests |
| **macOS (Apple Silicon)** | Wine 7.7 + Rosetta 2 + D3DMetal | Partial bring-up — `60 fps`, `20 draws/frame`, F10 UI live; display planes need native `d3dcompiler_47` (or SM fallback), audio muted |
| **Linux (x64)** | Wine / Proton + VKD3D-Proton | Theoretically possible — untested in this fork |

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
