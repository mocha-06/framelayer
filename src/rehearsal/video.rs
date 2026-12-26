use super::Feed;
use crate::layout::{Layout, Region};
use screencapturekit::{cm::CMSampleBufferExt, cv::CVPixelBufferLockFlags};
use std::{ffi::c_void, io};

#[repr(C)]
struct Buffer {
    data: *mut c_void,
    height: usize,
    width: usize,
    stride: usize,
}

#[link(name = "Accelerate", kind = "framework")]
unsafe extern "C" {
    fn vImageScale_ARGB8888(
        src: *const Buffer,
        dst: *const Buffer,
        temp: *mut c_void,
        flags: u32,
    ) -> isize;
}

fn offset(r: Region, [w, h]: [u32; 2], stride: usize, len: usize) -> io::Result<usize> {
    if r.width == 0
        || r.height == 0
        || r.x.checked_add(r.width).is_none_or(|n| n > w)
        || r.y.checked_add(r.height).is_none_or(|n| n > h)
        || stride < w as usize * 4
        || stride.checked_mul(h as usize).is_none_or(|n| n > len)
    {
        return Err(io::Error::other("映像の範囲が不正です"));
    }
    Ok(r.y as usize * stride + r.x as usize * 4)
}

pub(super) struct Frame<'a> {
    pub data: &'a [u8],
    pub size: [u32; 2],
    pub stride: usize,
}

impl Frame<'_> {
    pub fn paint(
        &self,
        canvas: &mut [u8],
        size: [u32; 2],
        mut area: Region,
        crop: Option<Region>,
        main: bool,
    ) -> io::Result<()> {
        let r = crop.unwrap_or(Region {
            x: 0,
            y: 0,
            width: self.size[0],
            height: self.size[1],
        });
        let from = offset(r, self.size, self.stride, self.data.len())?;
        // A window crop on the main layer is letterboxed in the preview too.
        if main && crop.is_some() {
            let ratio =
                (area.width as f64 / r.width as f64).min(area.height as f64 / r.height as f64);
            let w = (r.width as f64 * ratio).round() as u32;
            let h = (r.height as f64 * ratio).round() as u32;
            for row in area.y..area.y + area.height {
                let i = (row as usize * size[0] as usize + area.x as usize) * 4;
                canvas[i..i + area.width as usize * 4].fill(0);
            }
            area.x += (area.width - w) / 2;
            area.y += (area.height - h) / 2;
            area.width = w.max(1);
            area.height = h.max(1);
        }
        let stride = size[0] as usize * 4;
        let to = offset(area, size, stride, canvas.len())?;
        let src = Buffer {
            data: self.data[from..].as_ptr().cast_mut().cast(),
            height: r.height as usize,
            width: r.width as usize,
            stride: self.stride,
        };
        let dst = Buffer {
            data: canvas[to..].as_mut_ptr().cast(),
            height: area.height as usize,
            width: area.width as usize,
            stride,
        };
        // SAFETY: both regions are bounds-checked, non-overlapping and live for this
        // synchronous call. vImage scales four packed channels without reordering them.
        let result = unsafe { vImageScale_ARGB8888(&src, &dst, std::ptr::null_mut(), 0) };
        if result != 0 {
            return Err(io::Error::other(format!(
                "映像の拡縮に失敗しました ({result})"
            )));
        }
        Ok(())
    }
}

pub(super) fn compose(
    layout: &Layout,
    inputs: &[Feed],
    time: f64,
    canvas: &mut [u8],
) -> io::Result<()> {
    canvas.fill(0);
    for &(slot, area) in &layout.areas {
        let sample = inputs[slot]
            .at(time)
            .ok_or_else(|| io::Error::other("映像を受信してから再度開始してください"))?;
        let buffer = sample
            .pixel_buffer()
            .ok_or_else(|| io::Error::other("映像データがありません"))?;
        let guard = buffer
            .lock(CVPixelBufferLockFlags::READ_ONLY)
            .map_err(|_| io::Error::other("映像を読み取れません"))?;
        // SAFETY: capture uses a single BGRA plane. The read guard lives through paint.
        let data =
            unsafe { guard.as_slice() }.ok_or_else(|| io::Error::other("映像バッファが空です"))?;
        Frame {
            data,
            size: [guard.width() as u32, guard.height() as u32],
            stride: guard.bytes_per_row(),
        }
        .paint(
            canvas,
            layout.size,
            area,
            layout.window_crops[slot],
            slot == 0,
        )?;
    }
    Ok(())
}
