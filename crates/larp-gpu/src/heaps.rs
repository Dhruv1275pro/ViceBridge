//! Host buffers cut from heaps of ours, for the buffers a frame makes and
//! lets go.
//!
//! A committed buffer is an allocation of the graphics kernel's on
//! Microsoft's runtime (`crate::made`): made and freed every frame by the
//! hundred, they keep the card at paging work. A placed buffer is a piece of
//! a heap that stays: making one maps nothing, and letting it go gives its
//! piece back for the next. vkd3d-proton cuts its buffers so by itself.
//!
//! A piece is whole multiples of 64 KiB, the alignment D3D12 places a
//! buffer on; it is given back when the host destroys the buffer, by a
//! private-data object of the buffer's that the host releases then (as
//! `crate::host`'s `Gone`). The layer lets a buffer go only once the
//! submissions that name it have finished (`crate::host::retire`, a list's
//! reset), so a piece is never taken again while the card may use it.
//!
//! What a piece holds when it is taken again is what the buffer before it
//! held: a committed buffer starts zeroed, a placed one does not. So only
//! buffers whose taker writes every byte it reads later are cut here: upload
//! memory the CPU fills, read-back buffers a copy fills, ray tracing's
//! structures, scratch, decoded inputs, instance arrays and compacted sizes
//! (zeroed by their maker), and a list's indirect arguments. Host copies of
//! title memory, which are read where nothing was written, stay committed
//! (the fed graphics heap's is placed over a heap of its own, new and
//! zeroed: `Host::uav_buffer_in_heap`).
//!
//! A piece may also be taken with no buffer in it ([`Tiles`]): the memory
//! that tiles of a reserved buffer are mapped to, ray tracing's structure
//! memory and positions' pool (`crate::sparse`), whose takers write every
//! byte before it is read too.
//!
//! **Heaps go back.** A piece is taken from the fullest heap that has room
//! for it, so that pieces gather in few heaps and the others empty. A heap
//! with every piece free is released, but for one spare of each kind kept
//! empty for the next buffers: made and let go every frame, they would
//! otherwise make and release a heap at the boundary, also while the card's
//! use is past the layer's target, where it stays on a small card. So
//! memory the reserved buffers give back is the card's again, but for one
//! heap. A heap's number stays its own while it lives (pieces name it); a released
//! one's number is taken by the next heap made. Releasing is safe once every
//! piece is free: a buffer's piece is given back when the host destroys the
//! buffer, and a [`Tiles`] only once no tile is mapped to it and no
//! submission may use it.
//!
//! **The lock.** `POOLS` protects the table of heaps and their free pieces.
//! The driver call that makes a heap is made with no lock held; the heap is
//! installed under the lock afterwards, its number looked for again there
//! ([`take`]). A heap is released after the lock is let go ([`put_back`]).

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

/// A heap's size, and the largest buffer cut from one (larger ones are
/// committed, as before).
const HEAP: u64 = 128 << 20;
const MOST: u64 = 32 << 20;
/// Smaller slab and piece cap for PC-side pools under `LARP_LOW_RAM_HOST=1`;
/// callers requesting more fall back cleanly to committed resources.
const LOW_RAM_PC_HEAP: u64 = 16 << 20;
const LOW_RAM_PC_MOST: u64 = 16 << 20;
/// Smaller card slabs under `LARP_LOW_RAM_HOST=1` to cap per-heap fragmentation waste.
const LOW_RAM_CARD_HEAP: u64 = 32 << 20;
const LOW_RAM_CARD_MOST: u64 = 32 << 20;
/// Idle grace windows before releasing empty heaps under `LARP_LOW_RAM_HOST=1`
/// (once all submissions active at the time the heap emptied have finished).
const LOW_RAM_PC_IDLE_MS: u64 = 1_000;
const LOW_RAM_PC_AGGRESSIVE_IDLE_MS: u64 = 250;
const LOW_RAM_CARD_IDLE_MS: u64 = 2_000;
const LOW_RAM_CARD_AGGRESSIVE_IDLE_MS: u64 = 500;
/// What a buffer is placed on (`D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT`).
const STEP: u64 = 64 << 10;

/// Where a buffer's memory is and how it is reached.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Kind {
    /// The card's memory; shaders may write it.
    Card = 0,
    /// Upload memory, mapped for writing.
    Upload = 1,
    /// Read-back memory.
    ReadBack = 2,
    /// System memory the CPU maps (write-back) and shaders read and write
    /// (`Host::shared_buffer`'s).
    Shared = 3,
}

impl Kind {
    /// Where its heaps lie, for `crate::hostmem`.
    fn place(self) -> crate::hostmem::Place {
        if self == Kind::Card { crate::hostmem::Place::Card } else { crate::hostmem::Place::Pc }
    }
}

fn pool_shape(kind: Kind, low_ram_host: bool) -> (u64, u64) {
    if low_ram_host && kind == Kind::Card {
        (LOW_RAM_CARD_HEAP, LOW_RAM_CARD_MOST)
    } else if low_ram_host {
        (LOW_RAM_PC_HEAP, LOW_RAM_PC_MOST)
    } else {
        (HEAP, MOST)
    }
}

fn keep_empty_spare() -> bool {
    true
}

fn should_release_heap(
    empty: bool,
    has_other_empty: bool,
    keep_spare: bool,
    low_ram_host: bool,
) -> bool {
    empty && !low_ram_host && (!keep_spare || has_other_empty)
}

fn idle_trim_ms(kind: usize, aggressive: bool) -> u64 {
    match (kind == Kind::Card as usize, aggressive) {
        (true, true) => LOW_RAM_CARD_AGGRESSIVE_IDLE_MS,
        (true, false) => LOW_RAM_CARD_IDLE_MS,
        (false, true) => LOW_RAM_PC_AGGRESSIVE_IDLE_MS,
        (false, false) => LOW_RAM_PC_IDLE_MS,
    }
}

fn should_trim_empty_heap(
    empty: bool,
    emptied_sub: u64,
    finished: u64,
    empty_since_ms: Option<u64>,
    now_ms: u64,
    idle_ms: u64,
) -> bool {
    empty
        && emptied_sub <= finished
        && empty_since_ms.is_some_and(|since| now_ms.saturating_sub(since) >= idle_ms)
}

/// Logs once at host startup when `LARP_LOW_RAM_HOST=1` shrinks slabs.
pub(crate) fn log_low_ram_once() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if crate::host::low_ram_host() {
        ONCE.call_once(|| {
            tracing::info!(
                pc_slab_mb = LOW_RAM_PC_HEAP >> 20,
                card_slab_mb = LOW_RAM_CARD_HEAP >> 20,
                default_mb = HEAP >> 20,
                idle_trim_empty_heaps = true,
                "LARP_LOW_RAM_HOST: shrunk Card/PC slabs (32/16 MiB) and enabled idle empty-heap trimming"
            );
        });
    }
}

struct Heap {
    heap: ID3D12Heap,
    size: u64,
    /// Free pieces: offset to length, none touching another.
    free: BTreeMap<u64, u64>,
    /// Their bytes.
    free_bytes: u64,
    /// When this heap became completely empty (`LARP_LOW_RAM_HOST=1` idle trim).
    empty_since_ms: Option<u64>,
    /// Last started submission when this heap became completely empty.
    emptied_sub: u64,
}

impl Heap {
    fn empty(&self) -> bool {
        self.free_bytes == self.size
    }
}

#[derive(Default)]
struct Pool {
    /// By number; `None`: released, the number free for the next heap made.
    heaps: Vec<Option<Heap>>,
    /// Said once: no more heaps of this kind can be made.
    refused: bool,
}
// SAFETY: D3D12 heaps are free-threaded.
unsafe impl Send for Pool {}

static POOLS: Mutex<[Pool; 4]> = Mutex::new([
    Pool { heaps: Vec::new(), refused: false },
    Pool { heaps: Vec::new(), refused: false },
    Pool { heaps: Vec::new(), refused: false },
    Pool { heaps: Vec::new(), refused: false },
]);

/// Buffers placed, buffers given back, pieces lost (a buffer that took no
/// private data), heaps released.
static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn pools() -> std::sync::MutexGuard<'static, [Pool; 4]> {
    POOLS.lock().unwrap_or_else(|e| e.into_inner())
}

/// A piece of `len` bytes of a heap of `kind`: the heap, its number and the
/// offset. Taken from the fullest heap with a free piece that long (module
/// comment, "Heaps go back"), first fit within it; a heap is made when none
/// has room.
///
/// `POOLS` protects the table only: the heap is made with no lock held, so
/// that a creation (a driver call of 128 MiB) never holds up the buffers the
/// host gives back ([`put_back`]) or another take that finds room. The made
/// heap is then installed under the lock, in a free number looked for again
/// (one may have been released meanwhile), with its first piece cut from it.
/// A heap is in `POOLS` only once installed, so nothing cuts from it or
/// releases it before. Two takes short of room at once make a heap each; one
/// that empties goes by the rule for empty heaps, as any other.
#[track_caller]
fn take(device: &ID3D12Device, kind: Kind, len: u64) -> Option<(ID3D12Heap, usize, u64)> {
    {
        let mut pools = pools();
        let pool = &mut pools[kind as usize];
        let fullest = pool
            .heaps
            .iter()
            .enumerate()
            .filter_map(|(i, h)| {
                let h = h.as_ref()?;
                let (&at, &n) = h.free.iter().find(|&(_, &n)| n >= len)?;
                Some((h.free_bytes, i, at, n))
            })
            .min_by_key(|&(free, ..)| free);
        if let Some((_, i, at, n)) = fullest
            && let Some(h) = pool.heaps[i].as_mut()
        {
            h.free.remove(&at);
            if n > len {
                h.free.insert(at + len, n - len);
            }
            h.free_bytes -= len;
            h.empty_since_ms = None;
            return Some((h.heap.clone(), i, at));
        }
        if pool.refused {
            return None;
        }
    }
    let (heap_size, _) = pool_shape(kind, crate::host::low_ram_host());
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: heap_size,
        Properties: match kind {
            Kind::Card => D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Kind::Upload => D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() },
            Kind::ReadBack => D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() },
            Kind::Shared => D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_CUSTOM,
                CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
                MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
                ..Default::default()
            },
        },
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    let made = unsafe { device.CreateHeap(&desc, &mut heap) };
    let Some(heap) = made.ok().and(heap) else {
        let mut pools = pools();
        let pool = &mut pools[kind as usize];
        if !pool.refused {
            pool.refused = true;
            tracing::warn!(kind = kind as usize, "no heap for placed buffers: buffers of this kind are committed from now on");
        }
        return None;
    };
    crate::made::at("heap of placed buffers", heap_size);
    crate::hostmem::heap_of_pieces(kind.place(), heap_size);
    crate::residency::set_heap(
        device,
        &heap,
        if kind == Kind::Card { crate::residency::Priority::Critical } else { crate::residency::Priority::Low },
    );
    crate::host::name(&heap, || "a heap of placed buffers".into());
    let mut free = BTreeMap::new();
    if heap_size > len {
        free.insert(len, heap_size - len);
    }
    let made = Heap {
        heap: heap.clone(),
        size: heap_size,
        free,
        free_bytes: heap_size - len,
        empty_since_ms: None,
        emptied_sub: 0,
    };
    let mut pools = pools();
    let pool = &mut pools[kind as usize];
    let number = match pool.heaps.iter().position(Option::is_none) {
        Some(i) => {
            pool.heaps[i] = Some(made);
            i
        }
        None => {
            pool.heaps.push(Some(made));
            pool.heaps.len() - 1
        }
    };
    Some((heap, number, 0))
}

/// Gives a placed buffer's piece back ([`put_back`]), counted.
fn give(kind: usize, heap: usize, at: u64, len: u64) {
    put_back(kind, heap, at, len);
    COUNT[1].fetch_add(1, Ordering::Relaxed);
}

/// A piece free again: joined with the free pieces beside it. A heap it
/// leaves empty is released unless it is its kind's spare (module comment,
/// "Heaps go back").
fn put_back(kind: usize, heap: usize, mut at: u64, mut len: u64) {
    let keep_spare = keep_empty_spare();
    let low_ram = crate::host::low_ram_host();
    let released = {
        let mut pools = pools();
        let pool = &mut pools[kind];
        let Some(Some(h)) = pool.heaps.get_mut(heap) else { return };
        h.free_bytes += len;
        if let Some((&before, &n)) = h.free.range(..at).next_back()
            && before + n == at
        {
            h.free.remove(&before);
            at = before;
            len += n;
        }
        if let Some(&n) = h.free.get(&(at + len)) {
            h.free.remove(&(at + len));
            len += n;
        }
        h.free.insert(at, len);
        let empty = h.empty();
        if empty && low_ram {
            h.empty_since_ms.get_or_insert_with(crate::host::now_ms);
            h.emptied_sub = crate::host::started();
        }
        let other_empty = if keep_spare && empty {
            pool.heaps
                .iter()
                .enumerate()
                .any(|(i, h)| i != heap && h.as_ref().is_some_and(Heap::empty))
        } else {
            false
        };
        if should_release_heap(empty, other_empty, keep_spare, low_ram) {
            pool.heaps[heap].take()
        } else {
            None
        }
    };
    // Dropped outside the lock: the host's release of the heap.
    if let Some(h) = released {
        let place = if kind == Kind::Card as usize { crate::hostmem::Place::Card } else { crate::hostmem::Place::Pc };
        crate::hostmem::heap_of_pieces_gone(place, h.size);
        COUNT[3].fetch_add(1, Ordering::Relaxed);
        drop(h);
    }
}

/// Releases empty heaps that have remained idle past their grace window under
/// `LARP_LOW_RAM_HOST=1`, once every submission active when they emptied has
/// finished. No-op when `LARP_LOW_RAM_HOST` is off.
pub(crate) fn trim_idle(finished: u64, now_ms: u64, aggressive: bool) {
    if !crate::host::low_ram_host() {
        return;
    }
    let mut released: Vec<(crate::hostmem::Place, Heap)> = Vec::new();
    {
        let mut pools = pools();
        for (kind, pool) in pools.iter_mut().enumerate() {
            let idle_ms = idle_trim_ms(kind, aggressive);
            let place = if kind == Kind::Card as usize {
                crate::hostmem::Place::Card
            } else {
                crate::hostmem::Place::Pc
            };
            let mut keep_card_spare = kind == Kind::Card as usize && !aggressive;
            for slot in &mut pool.heaps {
                let trim = slot.as_ref().is_some_and(|h| {
                    should_trim_empty_heap(
                        h.empty(),
                        h.emptied_sub,
                        finished,
                        h.empty_since_ms,
                        now_ms,
                        idle_ms,
                    )
                });
                if !trim {
                    continue;
                }
                if keep_card_spare {
                    keep_card_spare = false;
                    continue;
                }
                if let Some(h) = slot.take() {
                    released.push((place, h));
                }
            }
        }
    }
    if !released.is_empty() {
        let count = released.len();
        let bytes: u64 = released.iter().map(|(_, h)| h.size).sum();
        for (place, h) in released {
            crate::hostmem::heap_of_pieces_gone(place, h.size);
            COUNT[3].fetch_add(1, Ordering::Relaxed);
            drop(h);
        }
        tracing::debug!(
            heaps = count,
            mb = bytes >> 20,
            aggressive,
            "LARP_LOW_RAM_HOST: trimmed idle empty buffer heaps"
        );
    }
}

/// The piece a placed buffer lies in, given back when the host destroys the
/// buffer: private data of the buffer, a minimal COM object (its first
/// field the table of `IUnknown`'s three methods). Its bytes are counted in
/// `pool` (`crate::hostmem`) while it is taken.
#[repr(C)]
struct Piece {
    methods: &'static Methods,
    refs: AtomicU32,
    pool: crate::hostmem::Pool,
    kind: Kind,
    heap: usize,
    at: u64,
    len: u64,
}

#[repr(C)]
struct Methods {
    query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

static METHODS: Methods = Methods { query: Piece::query, add_ref: Piece::add_ref, release: Piece::release };

/// The key of a [`Piece`] in a buffer's private data.
const KEY: GUID = GUID::from_u128(0x8f3a_2c51_6d0b_4e7a_9c14_5b2e_71d8_a6f3);

impl Piece {
    unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        if out.is_null() {
            return windows::Win32::Foundation::E_POINTER;
        }
        // SAFETY: the caller's pointers; `this` is a live `Piece`.
        unsafe {
            if !iid.is_null() && *iid == IUnknown::IID {
                Piece::add_ref(this);
                *out = this;
                return windows::Win32::Foundation::S_OK;
            }
            *out = std::ptr::null_mut();
        }
        windows::Win32::Foundation::E_NOINTERFACE
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: a live `Piece`.
        unsafe { &*this.cast::<Piece>() }.refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: a live `Piece`.
        let left = unsafe { &*this.cast::<Piece>() }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            // SAFETY: the last reference: made by `Box::into_raw` in `buffer`.
            let piece = unsafe { Box::from_raw(this.cast::<Piece>()) };
            crate::hostmem::piece_back(piece.pool, piece.kind.place(), piece.len);
            give(piece.kind as usize, piece.heap, piece.at, piece.len);
        }
        left
    }
}

/// A buffer of `size` bytes of `kind` for `pool`, placed in a heap of ours,
/// starting in `state` with `flags`; `None` where it is too large for one
/// or no heap can be made (the caller makes a committed one, as before).
/// Its bytes are not zeroed.
#[track_caller]
pub(crate) fn buffer(
    device: &ID3D12Device,
    kind: Kind,
    pool: crate::hostmem::Pool,
    size: u64,
    state: D3D12_RESOURCE_STATES,
    flags: D3D12_RESOURCE_FLAGS,
) -> Option<ID3D12Resource> {
    let len = size.max(1).next_multiple_of(STEP);
    let (_, most) = pool_shape(kind, crate::host::low_ram_host());
    if len > most {
        return None;
    }
    let (heap, number, at) = take(device, kind, len)?;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size.max(1),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: flags,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: a heap of ours and a piece of it nothing else lies in.
    let placed = unsafe { device.CreatePlacedResource(&heap, at, &desc, state, None, &mut made) };
    let Some(buffer) = placed.as_ref().ok().and(made) else {
        give(kind as usize, number, at, len);
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                error = ?placed.err(),
                size,
                kind = kind as usize,
                "a buffer could not be placed in a heap of ours: committed instead (said once)"
            );
        });
        return None;
    };
    let piece = Box::into_raw(Box::new(Piece {
        methods: &METHODS,
        refs: AtomicU32::new(1),
        pool,
        kind,
        heap: number,
        at,
        len,
    }));
    // SAFETY: a COM object of ours, its first field its method table; the
    // `IUnknown` made here owns the reference it was made with.
    let unknown = unsafe { IUnknown::from_raw(piece.cast()) };
    // SAFETY: a plain call on a live buffer; the host takes a reference of
    // its own, and releases it when it destroys the buffer.
    if unsafe { buffer.SetPrivateDataInterface(&KEY, &unknown) }.is_err() {
        // The piece is given back when `unknown` goes, right here: keep it
        // out of the heap instead, so that nothing else is placed in it
        // while this buffer lives.
        std::mem::forget(unknown);
        COUNT[2].fetch_add(1, Ordering::Relaxed);
    }
    // Counted while taken; a lost piece stays counted, as it stays taken.
    crate::hostmem::piece(pool, kind.place(), len);
    COUNT[0].fetch_add(1, Ordering::Relaxed);
    Some(buffer)
}

/// A piece of a heap of ours with no buffer placed in it: memory that tiles of a reserved
/// resource are mapped to (`crate::sparse`). Counted in its pool (`crate::hostmem`) while it is
/// held, and given back when it is dropped: its holder drops it only once no tile is mapped to
/// it and no submission that may use it is running, so a piece is never another buffer's while
/// the card may reach it through a mapping.
/// A piece that was one buffer's is another's only in a later submission: D3D12 needs no
/// aliasing barrier there ("the synchronization definition of ExecuteCommandLists is equivalent
/// to an aliasing barrier", `CreatePlacedResource`), and a buffer needs no initialization.
pub(crate) struct Tiles {
    heap: ID3D12Heap,
    number: usize,
    at: u64,
    len: u64,
    kind: Kind,
    pool: crate::hostmem::Pool,
}

// SAFETY: D3D12 heaps are free-threaded.
unsafe impl Send for Tiles {}
// SAFETY: as above.
unsafe impl Sync for Tiles {}

impl Tiles {
    /// The heap it lies in.
    pub(crate) fn heap(&self) -> &ID3D12Heap {
        &self.heap
    }

    /// Its offset in the heap, in bytes (on 64 KiB, a tile's size).
    pub(crate) fn at(&self) -> u64 {
        self.at
    }
}

impl Drop for Tiles {
    fn drop(&mut self) {
        crate::hostmem::piece_back(self.pool, self.kind.place(), self.len);
        put_back(self.kind as usize, self.number, self.at, self.len);
    }
}

/// A piece of `len` bytes (whole 64 KiB tiles, at most the largest piece a buffer is cut from)
/// of a heap of `kind` for `pool`, with no buffer in it; `None` where it is larger or no heap
/// has room and none can be made.
pub(crate) fn tiles(device: &ID3D12Device, kind: Kind, pool: crate::hostmem::Pool, len: u64) -> Option<Tiles> {
    let (_, most) = pool_shape(kind, crate::host::low_ram_host());
    if len == 0 || !len.is_multiple_of(STEP) || len > most {
        return None;
    }
    let (heap, number, at) = take(device, kind, len)?;
    crate::hostmem::piece(pool, kind.place(), len);
    Some(Tiles { heap, number, at, len, kind, pool })
}

/// For the line of `crate::made`: buffers placed and given back since the
/// start, pieces lost, heaps held, heaps released since the start.
pub(crate) fn counts() -> [u64; 5] {
    let heaps = pools().iter().map(|p| p.heaps.iter().flatten().count() as u64).sum();
    [
        COUNT[0].load(Ordering::Relaxed),
        COUNT[1].load(Ordering::Relaxed),
        COUNT[2].load(Ordering::Relaxed),
        heaps,
        COUNT[3].load(Ordering::Relaxed),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_ram_shrinks_pc_slabs_and_disables_empty_spares() {
        assert_eq!(pool_shape(Kind::Card, false), (128 << 20, 32 << 20));
        assert_eq!(pool_shape(Kind::Upload, false), (128 << 20, 32 << 20));
        assert_eq!(pool_shape(Kind::ReadBack, false), (128 << 20, 32 << 20));
        assert_eq!(pool_shape(Kind::Shared, false), (128 << 20, 32 << 20));

        assert_eq!(pool_shape(Kind::Card, true), (32 << 20, 32 << 20));
        assert_eq!(pool_shape(Kind::Upload, true), (16 << 20, 16 << 20));
        assert_eq!(pool_shape(Kind::ReadBack, true), (16 << 20, 16 << 20));
        assert_eq!(pool_shape(Kind::Shared, true), (16 << 20, 16 << 20));

        assert!(keep_empty_spare());

        assert!(!should_release_heap(
            true,
            false,
            keep_empty_spare(),
            true
        ));
        assert!(!should_release_heap(
            true,
            true,
            keep_empty_spare(),
            true
        ));
        assert!(!should_release_heap(
            true,
            false,
            true,
            false
        ));
        assert!(should_release_heap(
            true,
            true,
            true,
            false
        ));
        assert!(!should_release_heap(
            true,
            false,
            false,
            true
        ));
        assert!(!should_release_heap(
            false,
            true,
            false,
            true
        ));
        assert!(!should_release_heap(
            true,
            true,
            true,
            true
        ));
        assert!(should_release_heap(
            true,
            true,
            true,
            false
        ));
    }

    #[test]
    fn empty_heap_idle_trim_waits_for_submissions_and_grace_window() {
        // Not empty -> never trimmed.
        assert!(!should_trim_empty_heap(false, 1, 5, Some(100), 10_000, 250));
        // Emptied during an in-flight submission -> waits until finished catches up.
        assert!(!should_trim_empty_heap(true, 10, 9, Some(100), 10_000, 250));
        // Grace window not elapsed yet.
        assert!(!should_trim_empty_heap(true, 10, 10, Some(1_000), 1_249, 250));
        // Both submission and grace window satisfied -> trimmed.
        assert!(should_trim_empty_heap(true, 10, 10, Some(1_000), 1_250, 250));
    }
}
