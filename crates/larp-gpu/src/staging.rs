//! Upload memory for bytes the CPU sends to buffers in the card's memory.
//! A user cuts a piece of `n` bytes, writes the bytes into it, and queues a
//! copy out of it; the submission that takes the copy marks the piece taken
//! by its number. Pieces are cut from arenas of [`ARENA`] bytes, and an arena
//! is cut from again once nothing waits in it and the highest submission
//! that took a piece of it has finished. A piece of more than
//! [`ARENA_PIECE_MOST`] bytes is an upload buffer of its own, which the
//! caller retires once its copy is on a queue.
//!
//! Each user keeps its own [`Staging`] behind its own lock (the buffer
//! objects' uploads, `crate::shadow`; the fed heap, `crate::heapfeed`): the
//! arenas are written only under it.
//!
//! The lock protects the arenas; the host's call that makes upload memory is
//! made with no lock held, since the submitting thread waits for the users'
//! locks. So [`Staging::cut`] never makes memory: where no arena has room
//! and none is free, or the piece is a buffer of its own, it says what is
//! wanted ([`Want`]). The user lets its lock go, has it made
//! ([`Want::make`]), takes the lock again and cuts the piece from what was
//! made ([`Staging::cut_with`]). An arena made by a thread that another
//! thread's arena overtook meanwhile is a spare. Idle spares go back
//! after the load ([`Staging::trim`]).
//!
//! What the users keep for it: a piece's bytes are read and its copy queued
//! in one section of the user's lock, the cut included, so that a later
//! copy holds later bytes whichever threads make them.

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use crate::host::host;

/// Bytes of an upload arena.
const ARENA: u64 = 16 << 20;
const LOW_RAM_ARENA: u64 = 8 << 20;
/// An upload of more than this gets a buffer of its own.
const ARENA_PIECE_MOST: u64 = 4 << 20;
const IDLE_MS: u64 = 5_000;

fn arena_shape(low_ram_host: bool) -> (u64, u64) {
    if low_ram_host {
        (LOW_RAM_ARENA, ARENA_PIECE_MOST)
    } else {
        (ARENA, ARENA_PIECE_MOST)
    }
}

/// Upload memory cut for one upload: the CPU writes the piece, and the
/// copy of the submission that takes it reads it.
pub(crate) struct Piece {
    pub(crate) buffer: ID3D12Resource,
    /// Where the piece begins in `buffer`.
    pub(crate) offset: u64,
    /// Where the CPU writes it (`buffer`'s mapping at `offset`).
    pub(crate) data: *mut u8,
    /// The arena it was cut from; none for a buffer of its own.
    pub(crate) arena: Option<usize>,
}

/// One arena of upload memory.
struct Arena {
    buffer: ID3D12Resource,
    data: *mut u8,
    size: u64,
    /// Bytes cut since it was last (re)started.
    used: u64,
    usage: Usage,
}

#[derive(Default)]
struct Usage {
    /// Pieces cut and not yet taken by a submission.
    waiting: u32,
    /// The highest submission that took a piece of it: it is used again
    /// once that one has finished and nothing waits in it.
    sent_in: u64,
    idle_since: Option<u64>,
}

impl Usage {
    fn reusable(&self, finished: u64) -> bool {
        self.waiting == 0 && self.sent_in <= finished
    }

    fn expired_after(&mut self, finished: u64, now: u64, idle_ms: u64) -> bool {
        self.reusable(finished) && now.saturating_sub(*self.idle_since.get_or_insert(now)) >= idle_ms
    }

    #[cfg(test)]
    fn expired(&mut self, finished: u64, now: u64) -> bool {
        self.expired_after(finished, now, IDLE_MS)
    }
}

/// A user's arenas.
pub(crate) struct Staging {
    // Keep indices stable while queued pieces still refer to them.
    arenas: Vec<Option<Arena>>,
    /// The arena pieces are cut from now.
    current: Option<usize>,
    /// The name its arenas are given on the host.
    name: &'static str,
    /// Told of every upload buffer made: whether an arena, and its bytes.
    made: fn(bool, u64),
}

// SAFETY: the arenas' mappings are written only by the holder of the
// `Staging` (each user keeps it behind its own lock); D3D12 objects are
// free-threaded.
unsafe impl Send for Staging {}

impl Staging {
    /// No arenas yet. `name`: what its arenas are called on the host;
    /// `made`: told of each upload buffer made (whether an arena, bytes).
    pub(crate) const fn new(name: &'static str, made: fn(bool, u64)) -> Staging {
        Staging { arenas: Vec::new(), current: None, name, made }
    }

    /// Upload memory for `len` bytes: from an arena, or a buffer of its own
    /// over [`ARENA_PIECE_MOST`]. Makes nothing: where that takes upload
    /// memory not yet made, what is wanted, which the caller makes with its
    /// lock let go and cuts from with [`Staging::cut_with`].
    pub(crate) fn cut(&mut self, len: u64) -> Result<Piece, Want> {
        let (arena_bytes, piece_most) = arena_shape(crate::host::low_ram_host());
        let (name, made) = (self.name, self.made);
        let want = |own| Want { len, own, arena_bytes, name, made };
        if len > piece_most {
            return Err(want(true));
        }
        let piece = len.max(1).next_multiple_of(16);
        if !self.has_room(piece) {
            let finished = crate::host::finished();
            let free = self
                .arenas
                .iter()
                .position(|a| a.as_ref().is_some_and(|a| a.usage.reusable(finished)));
            let Some(i) = free else {
                return Err(want(false));
            };
            self.arenas[i].as_mut().unwrap().used = 0;
            self.current = Some(i);
        }
        Ok(self.cut_current(piece))
    }

    /// Upload memory for `len` bytes from `made` (a [`Want`]'s, made with
    /// no lock held): a buffer of its own is the piece; an arena is added
    /// to the arenas, becomes the current one if that has no room for the
    /// piece, and the piece is cut from the current one. `Err(made)`, with
    /// nothing changed, where `made` cannot hold the piece (an arena for a
    /// piece over [`ARENA_PIECE_MOST`], a buffer of its own shorter than
    /// `len`): never for the `len` of the [`Want`] it was made for. The
    /// caller drops it with its lock let go.
    pub(crate) fn cut_with(&mut self, len: u64, made: Made) -> Result<Piece, Made> {
        if made.own {
            if made.len < len {
                return Err(made);
            }
            return Ok(Piece { buffer: made.buffer, offset: 0, data: made.data, arena: None });
        }
        let (_, piece_most) = arena_shape(crate::host::low_ram_host());
        if len > piece_most {
            return Err(made);
        }
        let arena = Some(Arena {
            buffer: made.buffer,
            data: made.data,
            size: made.len,
            used: 0,
            usage: Usage::default(),
        });
        let i = self.arenas.iter().position(Option::is_none).unwrap_or(self.arenas.len());
        if i == self.arenas.len() {
            self.arenas.push(arena);
        } else {
            self.arenas[i] = arena;
        }
        let piece = len.max(1).next_multiple_of(16);
        if !self.has_room(piece) {
            self.current = Some(i);
        }
        Ok(self.cut_current(piece))
    }

    /// [`Staging::cut_with`] of `made` where there is some and it holds the
    /// piece, else [`Staging::cut`]. What of `made` is not used stays in it,
    /// for the caller to drop with its lock let go.
    pub(crate) fn cut_from(&mut self, len: u64, made: &mut Option<Made>) -> Result<Piece, Want> {
        match made.take().map(|m| self.cut_with(len, m)) {
            Some(Ok(piece)) => Ok(piece),
            Some(Err(m)) => {
                *made = Some(m);
                self.cut(len)
            }
            None => self.cut(len),
        }
    }

    fn has_room(&self, piece: u64) -> bool {
        self.current.is_some_and(|i| {
            let a = self.arenas[i].as_ref().unwrap();
            a.used + piece <= a.size
        })
    }

    /// A piece of `piece` bytes (on 16) from the current arena, which has
    /// room for it.
    fn cut_current(&mut self, piece: u64) -> Piece {
        let i = self.current.expect("an arena with room is current");
        let a = self.arenas[i].as_mut().unwrap();
        let at = a.used;
        a.used += piece;
        a.usage.waiting += 1;
        a.usage.idle_since = None;
        // SAFETY: inside the arena's mapping (`ARENA` bytes).
        Piece { buffer: a.buffer.clone(), offset: at, data: unsafe { a.data.add(at as usize) }, arena: Some(i) }
    }

    /// A piece cut from arena `arena` (a [`Piece`]'s) is taken by
    /// submission `number`: the arena is used again once that one has
    /// finished. Nothing for a buffer of its own.
    pub(crate) fn taken(&mut self, arena: Option<usize>, number: u64) {
        if let Some(i) = arena {
            let usage = &mut self.arenas[i].as_mut().unwrap().usage;
            usage.waiting = usage.waiting.saturating_sub(1);
            usage.sent_in = usage.sent_in.max(number);
        }
    }

    /// Takes spare arenas no upload has used for a while. Keep the current
    /// arena ready for the next cut. The caller drops the returned buffers
    /// outside its lock.
    pub(crate) fn trim(&mut self, finished: u64, now: u64) -> Vec<ID3D12Resource> {
        self.trim_with(finished, now, IDLE_MS, false)
    }

    /// Variant of [`Staging::trim`] with a custom `idle_ms`, optional eviction
    /// of `self.current` once reusable and expired, and an optional ceiling
    /// `max_retained_bytes` on idle/reusable retained arenas (releasing excess
    /// reusable arenas immediately once GPU work finishes).
    pub(crate) fn trim_capped(
        &mut self,
        finished: u64,
        now: u64,
        idle_ms: u64,
        trim_current: bool,
        max_retained_bytes: u64,
    ) -> Vec<ID3D12Resource> {
        let mut released = Vec::new();
        for (i, slot) in self.arenas.iter_mut().enumerate() {
            let is_current = Some(i) == self.current;
            if (trim_current || !is_current)
                && slot.as_mut().is_some_and(|a| a.usage.expired_after(finished, now, idle_ms))
            {
                if is_current {
                    self.current = None;
                }
                released.push(slot.take().unwrap().buffer);
            }
        }
        if max_retained_bytes < u64::MAX {
            let summary: Vec<(bool, bool, u64)> = self
                .arenas
                .iter()
                .enumerate()
                .filter_map(|(i, slot)| {
                    let a = slot.as_ref()?;
                    Some((Some(i) == self.current, a.usage.reusable(finished), a.size))
                })
                .collect();
            let slots_index: Vec<usize> = self
                .arenas
                .iter()
                .enumerate()
                .filter_map(|(i, slot)| slot.as_ref().map(|_| i))
                .collect();
            for summary_idx in excess_reusable_indices(&summary, trim_current, max_retained_bytes) {
                let i = slots_index[summary_idx];
                if Some(i) == self.current {
                    self.current = None;
                }
                if let Some(a) = self.arenas[i].take() {
                    released.push(a.buffer);
                }
            }
        }
        released
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn trim_with(
        &mut self,
        finished: u64,
        now: u64,
        idle_ms: u64,
        trim_current: bool,
    ) -> Vec<ID3D12Resource> {
        self.trim_capped(finished, now, idle_ms, trim_current, u64::MAX)
    }
}

/// Selects indices of reusable arenas to release immediately so total retained
/// reusable bytes stay at or below `max_retained_bytes`, preferring non-current
/// arenas before `current` (if `trim_current` is true).
fn excess_reusable_indices(
    slots: &[(bool, bool, u64)],
    trim_current: bool,
    max_retained_bytes: u64,
) -> Vec<usize> {
    if max_retained_bytes == u64::MAX {
        return Vec::new();
    }
    let mut reusable_bytes: u64 = slots
        .iter()
        .filter(|(_, reusable, _)| *reusable)
        .map(|(_, _, size)| *size)
        .sum();
    if reusable_bytes <= max_retained_bytes {
        return Vec::new();
    }
    let mut evict = Vec::new();
    for pass in [false, true] {
        if pass && !trim_current {
            break;
        }
        for (i, &(is_current, reusable, size)) in slots.iter().enumerate() {
            if reusable_bytes <= max_retained_bytes {
                break;
            }
            if is_current == pass && reusable {
                reusable_bytes = reusable_bytes.saturating_sub(size);
                evict.push(i);
            }
        }
    }
    evict
}

/// Upload memory a [`Staging::cut`] wants made: an arena, or a buffer of
/// its own of `len` bytes.
pub(crate) struct Want {
    len: u64,
    own: bool,
    arena_bytes: u64,
    name: &'static str,
    made: fn(bool, u64),
}

impl Want {
    /// Makes it on the host, with no lock of the user's held (the host's
    /// call may wait). `None` if the host made no upload buffer.
    pub(crate) fn make(self) -> Option<Made> {
        let host = host()?;
        let bytes = if self.own { self.len } else { self.arena_bytes };
        let (buffer, data) = host.upload_buffer(crate::hostmem::Pool::Upload, bytes)?;
        if !self.own {
            let name = self.name;
            crate::host::name(&buffer, || name.into());
        }
        (self.made)(!self.own, bytes);
        Some(Made { buffer, data, own: self.own, len: bytes })
    }
}

/// Upload memory made for a [`Want`], for [`Staging::cut_with`].
pub(crate) struct Made {
    buffer: ID3D12Resource,
    data: *mut u8,
    own: bool,
    len: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spare_waits_for_every_piece_and_its_last_submission() {
        let mut usage = Usage { waiting: 1, sent_in: 12, idle_since: None };
        assert!(!usage.expired(12, 0));
        assert!(!usage.expired(12, IDLE_MS));
        usage.waiting = 0;
        usage.sent_in = 14;
        assert!(!usage.expired(13, 2 * IDLE_MS));
        let idle_since = 3 * IDLE_MS;
        assert!(!usage.expired(14, idle_since));
        assert!(!usage.expired(14, idle_since + IDLE_MS - 1));
        assert!(usage.expired(14, idle_since + IDLE_MS));
        // Shorter custom idle_ms trims sooner once reusable.
        usage.idle_since = None;
        assert!(!usage.expired_after(14, 1_000, 500));
        assert!(!usage.expired_after(14, 1_499, 500));
        assert!(usage.expired_after(14, 1_500, 500));
    }

    #[test]
    fn arena_shape_shrinks_under_low_ram_host() {
        assert_eq!(arena_shape(false), (ARENA, ARENA_PIECE_MOST));
        assert_eq!(arena_shape(true), (LOW_RAM_ARENA, ARENA_PIECE_MOST));
    }

    #[test]
    fn excess_reusable_indices_prefers_spares_before_current() {
        const MIB: u64 = 1 << 20;
        // 3 reusable arenas of 8 MiB (index 1 is current), cap = 8 MiB -> releases spares 0 and 2, keeps current 1.
        let slots = [(false, true, 8 * MIB), (true, true, 8 * MIB), (false, true, 8 * MIB)];
        assert_eq!(excess_reusable_indices(&slots, true, 8 * MIB), vec![0, 2]);
        // Cap = 0 -> releases spares first, then current when trim_current is true.
        assert_eq!(excess_reusable_indices(&slots, true, 0), vec![0, 2, 1]);
        // When trim_current is false, current is preserved even if over cap.
        assert_eq!(excess_reusable_indices(&slots, false, 0), vec![0, 2]);
        // Non-reusable (in-flight) arenas are ignored.
        let busy = [(false, false, 8 * MIB), (true, true, 8 * MIB)];
        assert!(excess_reusable_indices(&busy, true, 8 * MIB).is_empty());
    }

    #[test]
    #[ignore = "requires D3D12 upload buffers"]
    fn trimming_a_spare_preserves_the_indices_of_queued_uploads() {
        let mut staging = Staging::new("test upload", |_, _| {});
        let make = || {
            Want { len: ARENA_PIECE_MOST, own: false, arena_bytes: ARENA, name: "test upload", made: |_, _| {} }
                .make()
                .unwrap()
        };
        let first = staging.cut_with(ARENA_PIECE_MOST, make()).ok().unwrap();
        for _ in 1..ARENA / ARENA_PIECE_MOST {
            let piece = staging.cut(ARENA_PIECE_MOST).ok().unwrap();
            staging.taken(piece.arena, 7);
        }
        let active = staging.cut_with(ARENA_PIECE_MOST, make()).ok().unwrap();
        assert_eq!(first.arena, Some(0));
        assert_eq!(active.arena, Some(1));

        assert!(staging.trim(7, IDLE_MS).is_empty());
        staging.taken(first.arena, 8);
        assert!(staging.trim(7, IDLE_MS * 2).is_empty());
        assert!(staging.trim(8, IDLE_MS * 3).is_empty());
        let released = staging.trim(8, IDLE_MS * 4);
        assert_eq!(released.as_slice(), &[first.buffer]);
        assert!(staging.arenas[0].is_none());
        staging.taken(active.arena, 9);
        let _ = staging.cut_with(ARENA_PIECE_MOST, make()).ok().unwrap();
        assert_eq!(staging.arenas.len(), 2);
        assert_eq!(staging.arenas[1].as_ref().unwrap().usage.sent_in, 9);
    }
}
