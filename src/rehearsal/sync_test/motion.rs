use super::*;
use crate::layout::Region;
use std::collections::HashSet;

// 16-bit counter, 2-bit source number and a 6-bit checksum. The strip occupies
// only the left 40% of each layer so the two insets do not hide the right cell.
fn code(slot: usize, id: usize) -> usize {
    let data = (slot << 16) | id;
    let check = (0..18).rev().fold(0usize, |crc, b| {
        let feedback = ((crc >> 5) ^ (data >> b)) & 1;
        ((crc << 1) & 63) ^ (feedback * 3)
    });
    data | (check << 18)
}

pub(super) struct Pattern(Vec<Vec<u8>>);
impl Pattern {
    pub fn new() -> Self {
        let rows = (0..32)
            .map(|y| {
                (0..3840)
                    .flat_map(|x| {
                        let n = ((x / 32 * 37 + y * 79) ^ (x / 128 * 23 + y * 11)) as u8;
                        [n, n.wrapping_mul(5), n.wrapping_add(83), 255]
                    })
                    .collect()
            })
            .collect();
        Self(rows)
    }
    pub fn frame(&self, slot: usize, id: usize, flash: bool) -> CVPixelBuffer {
        let b = CVPixelBuffer::create(1920, 1080, u32::from_be_bytes(*b"BGRA")).unwrap();
        let mut guard = b.lock(CVPixelBufferLockFlags::NONE).unwrap();
        let stride = guard.bytes_per_row();
        let bits = code(slot, id);
        let mut strip = [0u8; 768 * 4];
        for (bit, block) in strip.as_chunks_mut::<128>().0.iter_mut().enumerate() {
            block.fill(if bits & (1 << bit) == 0 { 16 } else { 235 });
        }
        // SAFETY: this newly allocated packed BGRA buffer is held under its
        // exclusive lock and has not yet been handed to a sample or reader.
        let data = unsafe { guard.as_slice_mut() }.unwrap();
        for (y, row) in data.chunks_exact_mut(stride).take(1080).enumerate() {
            let band = (y + id * (slot + 5)) / 32;
            let x = ((id * (11 + slot * 3) + band * 19) % 1920) * 4;
            row[..7680].copy_from_slice(&self.0[band % 32][x..x + 7680]);
            if (508..572).contains(&y) {
                row[..strip.len()].copy_from_slice(&strip);
                row[928 * 4..992 * 4].fill(if flash { 235 } else { 16 });
            }
        }
        drop(guard);
        b
    }
}

fn decode(row: &[u8], slot: usize, cell: usize, count: usize) -> Option<usize> {
    let mut bits = 0;
    for b in 0..24 {
        let x = (b * cell) + cell / 2;
        let value = row[x - 2..x + 2].iter().map(|v| *v as usize).sum::<usize>() / 4;
        if (80..=175).contains(&value) {
            return None;
        }
        bits |= usize::from(value > 128) << b;
    }
    let id = bits & 0xffff;
    (id < count && code(slot, id) == bits).then_some(id)
}

#[derive(Default, Debug, PartialEq)]
struct Stats {
    missing: usize,
    repeats: usize,
    reversed: usize,
    unreadable: usize,
    tail: usize,
    near_overrun: usize,
    anomalies: usize,
}

fn analyze(ids: &[Option<usize>], count: usize, slow: &HashSet<usize>) -> Stats {
    let mut stats = Stats::default();
    let mut seen = HashSet::new();
    let mut prev = None;
    for (i, &id) in ids.iter().enumerate() {
        let Some(n) = id else {
            stats.unreadable += 1;
            continue;
        };
        if i >= count && n == count - 1 && prev == Some(n) {
            stats.tail += 1;
            continue;
        }
        if !seen.insert(n) {
            stats.repeats += 1
        }
        if prev.is_some_and(|p| n < p) {
            stats.reversed += 1
        }
        if prev.is_some_and(|p| n != p + 1) {
            stats.anomalies += 1;
            if (i.saturating_sub(2)..=i).any(|j| slow.contains(&j)) {
                stats.near_overrun += 1
            }
        }
        prev = Some(n);
    }
    // Any unreadable frame could account for one unseen number. Report a lower bound.
    stats.missing = (count - seen.len()).saturating_sub(stats.unreadable);
    stats
}

// Four thin strips keep the decoded test data small even for a 5 minute run.
pub(super) fn inspect(path: &Path, areas: &[(usize, Region)], count: usize, slow: &HashSet<usize>) {
    let mut filter = String::from("[0:v]split=4[a0][a1][a2][a3];");
    for &(slot, r) in areas {
        let y = (r.y + r.height / 2) & !1;
        let w = r.width * 2 / 5;
        filter.push_str(&format!(
            "[a{slot}]crop={w}:2:{}:{y},pad=384:2:0:0[b{slot}];",
            r.x
        ));
    }
    filter.push_str("[b0][b1][b2][b3]vstack=inputs=4,format=gray");
    let result = composition::ffmpeg()
        .unwrap()
        .args(["-v", "error", "-i"])
        .arg(path)
        .args([
            "-filter_complex",
            &filter,
            "-an",
            "-vsync",
            "0",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let (frames, rest) = result.stdout.as_chunks::<3072>();
    assert!(rest.is_empty() && frames.len().abs_diff(count) <= 2);
    let mut invalid = 0;
    for &(slot, r) in areas {
        let ids: Vec<_> = frames
            .iter()
            .map(|f| decode(&f[slot * 768..], slot, r.width as usize / 60, count))
            .collect();
        let stats = analyze(&ids, count, slow);
        eprintln!("slot={slot} decoded={} {stats:?}", ids.len());
        invalid += stats.unreadable + stats.reversed;
    }
    assert_eq!(invalid, 0);
}

#[test]
fn counts_errors_and_excludes_end_hold() {
    let ids = [Some(0), Some(2), Some(2), Some(1), Some(4), Some(4)];
    assert_eq!(
        analyze(&ids, 5, &HashSet::from([0])),
        Stats {
            missing: 1,
            repeats: 1,
            reversed: 1,
            unreadable: 0,
            tail: 1,
            near_overrun: 2,
            anomalies: 4
        }
    );
    let uncertain = analyze(&[Some(0), None, Some(2)], 3, &HashSet::new());
    assert_eq!((uncertain.unreadable, uncertain.missing), (1, 0));
}
#[test]
fn damaged_codes_and_wrong_slot_are_rejected() {
    let mut row = [0; 192];
    for (i, b) in row.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        if code(2, 8999) & (1 << i) != 0 {
            b.fill(255);
        }
    }
    assert_eq!(decode(&row, 2, 8, 9000), Some(8999));
    assert_eq!(decode(&row, 1, 8, 9000), None);
    row[..8].fill(0);
    assert_eq!(decode(&row, 2, 8, 9000), None);
}
