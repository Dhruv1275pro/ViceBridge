# ViceBridge

**Run Xbox Series games on PC and Mac.**  
ViceBridge is a compatibility layer (forked from **AURA / larp**) with extra fallbacks so Xbox Series titles can run on **Windows**, **Apple Silicon Macs** (via Wine + D3DMetal), and **Linux** (via Wine / Proton).

![Uploading Screenshot 2026-12-17 at 3.55.30 PM.png…]()

> **Current Status:** Experimental macOS bring-up is active.  
> On an 8 GB MacBook Air, ViceBridge launches the title cleanly, displays the **F10 settings menu**, renders the **Account Picker and loading artwork at 60 fps**, and has reached **live 3D in-game rendering** (nighttime city skyline, character silhouette, foliage, and world geometry). Audio is currently muted on Wine 7.7, and 8 GB unified-memory stability / shader completeness in 3D scenes are the active focus.  
>
> *ViceBridge contains no game files, copyrighted assets, or third-party proprietary DLLs—you must supply your own legally obtained title files.*

---

## What Works Today

| Platform | How it Runs | Current Status |
|---|---|---|
| **macOS (Apple Silicon)** | Wine 7.7 + Rosetta 2 + D3DMetal | **60 fps** menus & loading artwork, **F10 UI**, keyboard/mouse input, **3D in-game scene reached** (character/foliage/skyline); **audio muted**, partial/no-op shaders & **8 GB memory ceiling** in 3D |
| **Windows 10/11 (x64)** | Native DirectX 12 | Builds in CI; runtime behavior untested in this fork |
| **Linux (x64)** | Wine / Proton + VKD3D-Proton | Supported by upstream base; untested in this fork |

### Requirements
* **macOS:** Apple Silicon Mac (M1 or newer), Rosetta 2, and a Wine + **D3DMetal** setup (Whisky, Sikarugir, Mythic, or Game Porting Toolkit). **16 GB+ unified memory strongly recommended** for full world streaming.
* **Windows:** Windows 10/11 (64-bit), DirectX 12 GPU, Rust (`x86_64-pc-windows-msvc`).
* **Linux:** Wine or Proton with VKD3D-Proton (Vulkan 1.3+ GPU).

---

## Why ViceBridge Exists (Plain Summary)

The upstream AURA / `larp` project relies on newer Windows DirectX 12 features that Wine translation layers—especially **D3DMetal** on macOS—do not yet implement in full. Without fallbacks, the game crashes immediately on launch or gets stuck behind a black screen or a hours-long shader compile freeze.

ViceBridge adds:
1. **Older DirectX 12 fallbacks** so D3DMetal doesn't crash on unimplemented Windows 11 APIs.
2. **macOS Wine / Rosetta 2 memory fixes** so Xbox memory allocations don't trigger fatal access faults.
3. **On-demand shader loading (`LARP_LAZY_PIPELINES=1`)** so you aren't stuck waiting through 50,000+ upfront shader compiles on a Mac.
4. **Shader compiler fallbacks & low-RAM throttling** so UI/loading screens render without needing manual Windows DLL workarounds and don't overwhelm Apple's Metal compiler.

---

## macOS Bring-Up Progress (Technical Log)

**Test machine:** Apple Silicon MacBook Air (**8 GB unified RAM**), macOS `Darwin 27.0.0`, Whisky `wine64` (Wine 7.7) + Rosetta 2 + D3DMetal (`AMD Compatibility Mode`, host DXR unavailable).

### Working Milestones
* **PE Image & DLL Binding:** Maps the Xbox Series main executable and title DLLs cleanly with `0` missing imports.
* **Memory Mapping & CPU Emulation:** Passes early `System Init` via `xmem` legacy `MEM_RESERVE` + placeholder split/coalesce emulation, `LARP_WC_DEMAND=0`, `LARP_WRITE_WATCH=0`, and runtime instruction patches (`extrq`/`insertq`, `clzero`, `monitorx`/`mwaitx`).
* **D3D12 / D3DMetal Presentation & F10 Settings:** Initializes the D3D12 device with legacy barriers/resources, opens the `1280x720` swapchain cleanly, and runs the **F10 Settings overlay** with live keyboard navigation at **60 fps (`16.7 ms/frame`)**.
* **UI, Account Picker & Full-Color Artwork:** With the SM `5_1 → 5_0/4_0` shader fallback in `host::compile` (plus `d3dcompiler_47`), `planes.rs` present planes compile without `0x80004001`, rendering the **Account Picker** prompt and **full-color loading artwork** (`10 draws/frame`, `60 fps`).
* **Render Phases & Live 3D World Reached:** Completes `pipelines: the title's render phases are built`, enables mesh shaders (`mesh shaders supported=true`), applies software-RT shader replacements (`shader-replace-softrt`), and enters live 3D gameplay frames—rendering the nighttime city skyline, character silhouette, chain-link fence, trees/foliage, and lighting on an 8 GB MacBook Air (**frames `12386–12389+`**, `905` PSOs compiled in play on `5a0d7c2` without crashing).
* **On-Demand Pipeline Thermal/Startup Relief:** `LARP_LAZY_PIPELINES=1` bypasses the `50,503`-pipeline upfront compile (~150 pipelines/min before stopping at `4500/50503` at 97°C), keeping loading/menu CPU temps around **~60°C** until world entry.

### Known Issues & Active Bottlenecks
* **8 GB Unified Memory & Metal OOM (`kIOGPUCommandBufferCallbackErrorOutOfMemory`):**
  * D3DMetal reports `5461 MB` VRAM and a `10922 MB` DXGI budget on an 8 GB (`8191 MB`) unified-memory Mac, while `tier=0` tiled resources force `pieces.rs` streamed geometry buffers to allocate whole `256 MiB` blocks (`card's own in use` climbing to `3.8–4.0 GB`). Once system RAM hits `~99%` (~60 MB free), Metal purges allocations, fails command buffers with `Code=8 Insufficient Memory`, and triggers a null-write crash in the title (`+0x23cf683`).
  * `--card-budget 2048` + `LARP_TEXTURE_DETAIL=2` + `LARP_HOST_RAM_FLOOR_MB=1536` reduces live host shadow copies from **`705 MB` down to `182–222 MB`**.
  * *Important note:* Lowering `--stream-budget` *with* `LARP_STREAM_KEEP_POOL=0` locks the streaming pool at its ceiling (~46,600 refusals/min via `LARP_PAGER_BACKOFF`) and stalls loading indefinitely; keep `LARP_STREAM_KEEP_POOL` at its default (`1`).
* **Concurrent Metal Shader Compilation (`XPC_ERROR_CONNECTION_INTERRUPTED`):**
  * Entering frame `8282`/`10482` compiles `~1,000+` mesh/pixel/compute PSOs across background workers plus up to 8 title command-list recording threads (`make_here`) simultaneously, crashing Apple's `MTLCompilerService` XPC (`AGXMetal13_3 Code=2`, marking PSOs as no-op) and spiking memory.
  * *Mitigation (`5a0d7c2`):* `pipeline/blobs.rs` serializes `Create*PipelineState` calls via `compile_guard` on low-memory (`<= 12 GiB`) Wine hosts, and `pipeline/make.rs` defaults `<= 10 GiB` Wine hosts to `1` pipeline worker (combined with `LARP_SUBRENDER_WORKERS=5` and `LARP_PIPELINE_BLOBS_MEMORY_MB=128`). This prevented the `10482` crash and carried cleanly to `687` PSOs (`1` XPC interrupt) before Metal hit `kIOGPUCommandBufferCallbackErrorOutOfMemory` at `2977 MB` card usage, after which later PSOs (`838–1004`) timed out as `no-op` (producing magenta/silhouette passes).
  * Separate shader incompatibility: a subset of shaders hit `AGXMetal13_3 Code=3 ("Unsupported i64 atomic operation for given target.")` and are marked no-op by D3DMetal.
* **Pipeline Disk Cache Persistence:** D3DMetal does not currently return cached driver blobs from `ID3D12PipelineState::GetCachedBlob` (`cache/pipelines/` retains no host blobs between runs).
* **Audio (Muted on Wine 7.7):** Audio packet decoding runs (`first packet decoded`) and standard WASAPI (`IAudioClient`) probes succeed, but `ISpatialAudioClient::IsAudioObjectFormatSupported` returns `E_NOTIMPL` (`0x80004001`), leaving output silent until an `ISpatialAudioClient` → `IAudioClient` fallback is implemented or Wine adds spatial audio support.

---

## Technical Architecture & Changes from Upstream (AURA / larp)

* **Enhanced Barriers & `ID3D12Device10` Bypass (`host.rs`, `resource.rs`):** Gates `Host::device10()` and `Host::format_casting()` on `EnhancedBarriersSupported`, preventing D3DMetal from reaching stubbed `CreateCommittedResource3` / `CreatePlacedResource2` calls (`0x80004005`) and falling back cleanly to `ResourceBarrier`, `CreateCommittedResource`, `CreatePlacedResource`, and legacy initial states.
* **Wine 7.7 / Rosetta 2 Memory & Fault Bypasses (`xmem.rs`):** Emulates `MEM_RESERVE_PLACEHOLDER` and `VirtualAlloc`/`VirtualFree` placeholder split/coalesce (`0x8002`) operations, with opt-in `LARP_WC_DEMAND=0` and `LARP_WRITE_WATCH=0` switches to avoid Wine/Rosetta 2 virtual-memory faults.
* **Lazy Pipeline Mode (`LARP_LAZY_PIPELINES=1`, `pipeline/make.rs`, `manifest.rs`):** Skips prewarming the ~50k–60k upfront pipeline queue and compiles only pipelines actively used by draws/dispatches.
* **Serialized Low-RAM Wine Compiles & Worker Caps (`pipeline/blobs.rs`, `pipeline/make.rs`):** Serializes host `Create*PipelineState` calls behind `compile_guard` on `<= 12 GiB` Wine hosts (or `LARP_PRELOAD_THREADS=1`) and caps unset pipeline workers to `(1, 1)` on `<= 10 GiB` Wine hosts so concurrent compiles do not crash out-of-process compilers or OOM unified RAM.
* **Shader Profile Fallback (`host::compile`):** Falls back from `vs_5_1` / `ps_5_1` / `cs_5_1` to `*_5_0` and `*_4_0` if `D3DCompile` rejects Shader Model 5.1 targets.
* **Cross-Platform Crate Isolation:** Guards Windows-specific bindings with `cfg(windows)` where appropriate so non-GPU crates can build and run unit tests natively on macOS.
* **Upstream AURA Base:** Retains software ray-tracing workarounds (`LARP_ALLOW_NO_RT`, `LARP_SOFT_RT`), CPU instruction patching, residency priority controls, and VRAM budget management (`--card-budget`, `--stream-budget`, `LARP_TEXTURE_DETAIL`).

---

## Building

### Windows (`x86_64-pc-windows-msvc`)
```bash
git clone https://github.com/Dhruv1275pro/ViceBridge.git
cd ViceBridge
cargo build --release -p larp --target x86_64-pc-windows-msvc
```

The build output is `target\x86_64-pc-windows-msvc\release\ViceBridge.exe` (the `larp` crate's binary target is named `ViceBridge`; the CI workflow copies it to `dist-out\bin\ViceBridge.exe`).

---

## Credits & License

ViceBridge is built with assistance from **Google Gemini**, **Antigravity**, and **Codex** for code analysis, refactoring, and legacy D3D12 fallback implementation.

### Upstream Lineage & Community Projects
* **[nogueiraaaabb/aura](https://github.com/nogueiraaaabb/aura)** — Direct fork base (software ray-tracing workarounds, VRAM pinning, pacing, and crash fixes).
* **[larpcity/larp](https://github.com/larpcity/larp)** — Original upstream base (`larp` 1.3.0 and v1.3.1-rc.2 render-target residency fix).
* **Fall3D2/Larp-Fall (v3.0.0)** — Ambient interior lighting without RT and frame generation integration (via AURA).
* **MrEikka / jaxe** — Origin of the frame generation code (via AURA).
* **port-gellhorn** — CPU instruction patches and audio decode thread (via AURA).
* **ka1qux/clancy-larp, skuza-oss/vodka, Androtim/MiniXS, shadder6/SHADDER, SpaYco/OceanDrive, gamingwithhomie69/larpcity** — Reference projects studied upstream for pacing, memory, and GPU fixes.

### License
ViceBridge is licensed under **GPL-3.0-or-later**, matching AURA and upstream `larp`. See `LICENSE` for full terms.
