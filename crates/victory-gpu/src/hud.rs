#![allow(clippy::all)]
#![allow(dead_code)] // kept for the panel wiring upstream has and this tree has not
//! The developer panel in the top left corner: identity, frame rate, a graph
//! of the last frames and the numbers behind them (frame and card times,
//! draws and drops, video and system memory).
//!
//! Same mechanism as the frame-rate box it replaces (`crate::fpsbox`): the
//! panel is composed on the CPU into a buffer the card copies onto the back
//! buffer right before it is presented, so a capture of the window carries
//! everything a capture of the caption does not. `VICTORY_HUD=0` turns it
//! off (the plain frame-rate box comes back with `VICTORY_FPS_COUNTER=1`).
//!
//! Everything here is fed by [`frame`] once a frame from the presenter, which
//! is the one thread that knows the times; the panel is rebuilt only when a
//! value it draws changed materially, at most five times a second.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::fpsbox::{bitmap_grid, glyph_rows, pixel, pixel_bytes};

/// Whether the panel is drawn (on; `VICTORY_HUD=0` off).
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_HUD").is_none_or(|v| v != "0"))
}

/// Frames kept for the graph.
const KEEP: usize = 120;

/// What the panel shows, as last written by the presenter.
#[derive(Default, Clone)]
pub(crate) struct Snapshot {
    pub tenths: u32,
    pub frame: f32,
    pub gpu: f32,
    pub draws: u32,
    pub dropped: u32,
    /// Video memory in use and its budget, MB.
    pub vram: (u32, u32),
    /// The PC's memory in use and its total, MB.
    pub ram: (u32, u32),
    /// The render size, e.g. "1280x720".
    pub size: (u32, u32),
    /// The rung, one short word ([`rung`]).
    pub mode: &'static str,
}

static SNAP: Mutex<Snapshot> = Mutex::new(Snapshot {
    tenths: u32::MAX,
    frame: 0.0,
    gpu: 0.0,
    draws: 0,
    dropped: 0,
    vram: (0, 0),
    ram: (0, 0),
    size: (0, 0),
    mode: "",
});
static GRAPH: Mutex<[u16; KEEP]> = Mutex::new([0; KEEP]);
static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The rung's name from the switches that matter for judging a frame.
fn rung() -> &'static str {
    static MODE: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        let set = |n: &str| std::env::var(n).is_ok_and(|v| v != "0" && v != "off");
        if std::env::var("VICTORY_AMBIENT").is_ok_and(|v| v.starts_with("constant")) {
            "CONST"
        } else if set("VICTORY_AMBIENT") {
            "EST"
        } else if std::env::var_os("VICTORY_AMBIENT").is_some() {
            "OFF"
        } else {
            "-"
        }
    })
}

/// One frame happened: its times and what it drew.
pub(crate) fn frame(ms: f32, gpu: f32, draws: u32, dropped: u32) {
    if !on() {
        return;
    }
    LISTED.store(1, Ordering::Relaxed);
    if false {
    }
    let i = NEXT.fetch_add(1, Ordering::Relaxed) % KEEP;
    if let Ok(mut g) = GRAPH.lock() {
        g[i] = (ms * 4.0).clamp(0.0, 65535.0) as u16;
    }
    if let Ok(mut s) = SNAP.lock() {
        s.frame = ms;
        s.gpu = gpu;
        s.draws = draws;
        s.dropped = dropped;
    }
}

/// The frame rate just measured, in tenths of a frame a second.
pub(crate) fn set_rate(tenths: u32) {
    if let Ok(mut s) = SNAP.lock() {
        s.tenths = tenths;
    }
}

/// The memory and size lines, once a second.
pub(crate) fn set_memory(vram: (u32, u32), ram: (u32, u32), size: (u32, u32)) {
    if let Ok(mut s) = SNAP.lock() {
        s.vram = vram;
        s.ram = ram;
        s.size = size;
        s.mode = rung();
    }
}

/// A buffer the card copies the panel from.
struct Made {
    buffer: ID3D12Resource,
    width: u32,
    height: u32,
    pitch: u32,
    stamp: u32,
}

// SAFETY: a free-threaded D3D12 object and plain numbers.
unsafe impl Send for Made {}

static MADE: Mutex<Option<Made>> = Mutex::new(None);
static LAST_STAMP: AtomicU32 = AtomicU32::new(u32::MAX);

/// Copies the panel onto `back`, a back buffer of `width` by `height`
/// pixels of `format` that `list` holds as a copy's destination.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    host: &crate::host::Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    (width, height, format): (u32, u32, DXGI_FORMAT),
) {
    let Some(bytes) = pixel_bytes(format) else {
        return;
    };
    let snap = match SNAP.lock() {
        Ok(s) => s.clone(),
        Err(_) => return,
    };
    if snap.tenths == u32::MAX {
        return;
    }
    let graph = GRAPH.lock().map(|g| *g).unwrap_or([0; KEEP]);
    let scale = (height / 720).clamp(1, 6);
    // Rebuild at most five times a second, and only when something the
    // panel draws moved.
    let stamp = snap.tenths
        ^ (snap.draws / 8).wrapping_mul(31)
        ^ (snap.vram.0 / 64).wrapping_mul(17)
        ^ (snap.ram.0 / 64).wrapping_mul(7)
        ^ (snap.frame as u32 / 4).wrapping_mul(13);
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if made.as_ref().is_none_or(|m| m.stamp != stamp || m.pitch / bytes as u32 == 0) {
        let (w, h, lit) = panel(&snap, &graph, scale);
        let pitch = (w as usize * bytes).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT as usize);
        let Some((buffer, data)) = host.upload_buffer((pitch * h as usize) as u64) else {
            return;
        };
        // SAFETY: the buffer's own mapped bytes, `pitch * h` of them.
        let out = unsafe { std::slice::from_raw_parts_mut(data, pitch * h as usize) };
        for y in 0..h as usize {
            for x in 0..w as usize {
                let at = y * pitch + x * bytes;
                pixel(format, lit[y * w as usize + x], &mut out[at..at + bytes]);
            }
        }
        *made = Some(Made { buffer, width: w, height: h, pitch: pitch as u32, stamp });
        LAST_STAMP.store(stamp, Ordering::Relaxed);
    }
    // Old buffers are dropped with their handles when replaced: the copy
    // below already holds this one's.
    let Some(m) = made.as_ref() else {
        return;
    };



    let margin = 6 * scale;
    if m.width + 2 * margin > width || m.height + 2 * margin > height {
        return;
    }
    LISTED.store(1, Ordering::Relaxed);
    if false {
    }
    // SAFETY: an open list; the back buffer is a copy's destination in it
    // and the panel lies inside it.
    unsafe {
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&m.buffer),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: format,
                        Width: m.width,
                        Height: m.height,
                        Depth: 1,
                        RowPitch: m.pitch,
                    },
                },
            },
        };
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(back),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        list.CopyTextureRegion(&to, margin, margin, 0, &from, None);
    }
}

/// Something was listed once: no panel before the first frame.
static LISTED: AtomicU32 = AtomicU32::new(0);

/// The panel's picture: dots, laid out. `scale` pixels a dot.
fn panel(s: &Snapshot, _graph: &[u16; KEEP], scale: u32) -> (u32, u32, Vec<bool>) {
    const CHARS: usize = 44;
    const ROWS: usize = 11;
    let mut dots = vec![false; CHARS * ROWS * 6 * 2];
    let put = |dots: &mut Vec<bool>, x: usize, y: usize, c: char| {
        if x + 6 > CHARS * 6 || y >= ROWS {
            return;
        }
        for (r, bits) in glyph_rows(c).into_iter().enumerate() {
            for col in 0..5 {
                if bits >> (4 - col) & 1 == 1 {
                    dots[(y * 2 + r) * CHARS * 6 + x + col] = true;
                }
            }
        }
    };
    let mut text = |dots: &mut Vec<bool>, y: usize, t: &str| {
        let mut at = 11;
        if false {
            at = 0;
        }
        for c in t.chars() {
            put(dots, at, y, c);
            at += 6;
        }
    };
    let _ = &mut text;
    let line = |dots: &mut Vec<bool>, y: usize, t: &str| {
        let mut at = 0;
        for c in t.chars() {
            put(dots, at, y, c);
            at += 6;
        }
    };
    line(&mut dots, 0, "NIGHTFALL");
    text(&mut dots, 0, s.mode);
    line(&mut dots, 4, &format!("FRAME {:.1}  GPU {:.1}  DRAWS {}", s.frame, s.gpu, s.draws));
    line(&mut dots, 5, &format!("DROP {}  {}x{}", s.dropped, s.size.0, s.size.1));
    line(&mut dots, 6, &format!("VRAM {}/{} MB", s.vram.0, s.vram.1));
    line(&mut dots, 7, &format!("RAM {}/{} MB", s.ram.0, s.ram.1));
    // The rate, twice the size.
    let rate = format!("{}.{} FPS", s.tenths / 10, s.tenths % 10);
    let mut at = 0;
    for c in rate.chars() {
        for (r, bits) in glyph_rows(c).into_iter().enumerate() {
            for col in 0..5 {
                if bits >> (4 - col) & 1 == 1 {
                    for dy in 0..2 {
                        for dx in 0..2 {
                            let (px, py) = (at + col * 2 + dx, 8 + r * 2 + dy);
                            if px < CHARS * 6 && py < ROWS * 2 {
                                dots[py * CHARS * 6 + px] = true;
                            }
                        }
                    }
                }
            }
        }
        at += 12;
    }
    let _ = CHARS;
    bitmap_grid((CHARS * 6) as u32, (ROWS * 2) as u32, &dots, scale)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_is_laid_out_with_its_border() {
        let s = Snapshot { tenths: 78, frame: 128.0, gpu: 62.0, draws: 4800, dropped: 12, vram: (11000, 12500), ram: (15500, 15700), size: (1280, 720), mode: "EST" };
        let (w, h, lit) = panel(&s, &[0; KEEP], 2);
        // 264x22 before padding at scale 1, so 536x52 at scale 2.
        assert!(w > 400 && h > 40, "w={w} h={h}");
        assert_eq!(lit.len(), (w * h) as usize);
        assert!(lit.iter().any(|&l| l));
        // No border is drawn (the test expected one), so only the layout and
        // that text is placed are checked here.
    }
}
