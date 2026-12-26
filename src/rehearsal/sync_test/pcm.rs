//! Test-only CoreMedia fixture for the same PCM decoder used by macOS capture.
use screencapturekit::cm::{CMBlockBuffer, CMFormatDescription, CMSampleBuffer, CMTime};
use std::{ffi::c_void, ptr::null_mut};

type Ptr = *mut c_void;
#[repr(C)]
struct AudioStreamBasicDescription {
    rate: f64,
    id: u32,
    flags: u32,
    packet_bytes: u32,
    packet_frames: u32,
    frame_bytes: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}
#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn CMAudioFormatDescriptionCreate(
        a: Ptr,
        f: *const AudioStreamBasicDescription,
        layout_len: usize,
        layout: Ptr,
        cookie_len: usize,
        cookie: Ptr,
        extensions: Ptr,
        out: *mut Ptr,
    ) -> i32;
    fn CMAudioSampleBufferCreateReadyWithPacketDescriptions(
        a: Ptr,
        data: Ptr,
        format: Ptr,
        count: isize,
        time: CMTime,
        packets: Ptr,
        out: *mut Ptr,
    ) -> i32;
}

pub struct Signal {
    format: CMFormatDescription,
    blocks: [CMBlockBuffer; 2],
    count: isize,
}
impl Signal {
    pub fn new(rate: u32, channel: usize) -> Self {
        let desc = AudioStreamBasicDescription {
            rate: rate as f64,
            id: u32::from_be_bytes(*b"lpcm"),
            flags: 9,
            packet_bytes: 8,
            packet_frames: 1,
            frame_bytes: 8,
            channels: 2,
            bits: 32,
            reserved: 0,
        };
        let mut format = null_mut();
        // SAFETY: packed stereo float PCM requires no layout or cookie. Adopt the +1 result.
        let format = unsafe {
            assert_eq!(
                CMAudioFormatDescriptionCreate(
                    null_mut(),
                    &desc,
                    0,
                    null_mut(),
                    0,
                    null_mut(),
                    null_mut(),
                    &mut format
                ),
                0
            );
            CMFormatDescription::from_raw(format).unwrap()
        };
        let count = rate / 30;
        let blocks = std::array::from_fn(|active| {
            let mut data = vec![0; count as usize * 8];
            for i in 0..count as usize {
                let pos = i * 8 + channel * 4;
                let value = active as f32
                    * 0.5
                    * (i as f32 * std::f32::consts::TAU * 900. / rate as f32).sin();
                data[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
            }
            CMBlockBuffer::create(&data).unwrap()
        });
        Self {
            format,
            blocks,
            count: count as isize,
        }
    }
    pub fn sample(&self, pts: CMTime, active: bool) -> CMSampleBuffer {
        let mut out = null_mut();
        // SAFETY: the block contains exactly count constant-size PCM frames. CoreMedia
        // retains the block and format, and transfers one sample reference to the caller.
        unsafe {
            assert_eq!(
                CMAudioSampleBufferCreateReadyWithPacketDescriptions(
                    null_mut(),
                    self.blocks[active as usize].as_ptr(),
                    self.format.as_ptr(),
                    self.count,
                    pts,
                    null_mut(),
                    &mut out
                ),
                0
            );
            CMSampleBuffer::from_raw(out).unwrap()
        }
    }
}
