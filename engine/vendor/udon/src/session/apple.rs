//! iOS output through the RemoteIO audio unit. The app owns the AVAudioSession; this only renders.

use crate::{error::Error, session, source::{self, ChannelCount, SampleRate, Source}};
use std::{ffi::c_void, ptr, sync::Mutex};

type AudioUnit = *mut c_void;

#[repr(C)]
struct AudioComponentDescription {
    component_type: u32,
    component_sub_type: u32,
    component_manufacturer: u32,
    component_flags: u32,
    component_flags_mask: u32,
}

#[repr(C)]
struct AudioStreamBasicDescription {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels_per_frame: u32,
    bits_per_channel: u32,
    reserved: u32,
}

#[repr(C)]
struct AudioBuffer {
    number_channels: u32,
    data_byte_size: u32,
    data: *mut c_void,
}

#[repr(C)]
struct AudioBufferList {
    number_buffers: u32,
    buffers: [AudioBuffer; 1],
}

type RenderCallback = unsafe extern "C" fn(
    refcon: *mut c_void,
    action_flags: *mut u32,
    time_stamp: *const c_void,
    bus_number: u32,
    number_frames: u32,
    data: *mut AudioBufferList,
) -> i32;

#[repr(C)]
struct RenderCallbackStruct {
    proc_: RenderCallback,
    refcon: *mut c_void,
}

#[link(name = "AudioToolbox", kind = "framework")]
extern "C" {
    fn AudioComponentFindNext(component: *mut c_void, desc: *const AudioComponentDescription) -> *mut c_void;
    fn AudioComponentInstanceNew(component: *mut c_void, out: *mut AudioUnit) -> i32;
    fn AudioComponentInstanceDispose(unit: AudioUnit) -> i32;
    fn AudioUnitSetProperty(
        unit: AudioUnit,
        property: u32,
        scope: u32,
        element: u32,
        data: *const c_void,
        size: u32,
    ) -> i32;
    fn AudioUnitInitialize(unit: AudioUnit) -> i32;
    fn AudioOutputUnitStart(unit: AudioUnit) -> i32;
    fn AudioOutputUnitStop(unit: AudioUnit) -> i32;
}

const TYPE_OUTPUT: u32 = u32::from_be_bytes(*b"auou");
const SUBTYPE_REMOTE_IO: u32 = u32::from_be_bytes(*b"rioc");
const MANUFACTURER_APPLE: u32 = u32::from_be_bytes(*b"appl");
const FORMAT_LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
/// Float, packed (native endian).
const FORMAT_FLAGS: u32 = 1 | 8;
const PROPERTY_STREAM_FORMAT: u32 = 8;
const PROPERTY_MAX_FRAMES: u32 = 14;
const PROPERTY_RENDER_CALLBACK: u32 = 23;
const SCOPE_GLOBAL: u32 = 0;
const SCOPE_INPUT: u32 = 1;

const CHANNELS: usize = 2;

struct Output {
    /// The running `AudioUnit`, as an address so it can live in a static.
    unit: Option<usize>,
    paused: bool,
}

static OUTPUT: Mutex<Output> = Mutex::new(Output { unit: None, paused: false });

/// Stops or (re)starts the output. Resuming also recovers from an audio session interruption.
pub fn set_paused(paused: bool) {
    let mut output = OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
    output.paused = paused;
    if let Some(unit) = output.unit {
        let status = unsafe {
            if paused { AudioOutputUnitStop(unit as AudioUnit) } else { AudioOutputUnitStart(unit as AudioUnit) }
        };
        if status != 0 {
            eprintln!("[audio] {} failed: {}", if paused { "stop" } else { "start" }, status);
        }
    }
}

pub struct Device;
pub struct OutputStream;
pub struct Session;

impl Device {
    pub fn channel_count(&self) -> ChannelCount {
        source::consts::CH_STEREO
    }

    pub fn sample_rate(&self) -> SampleRate {
        source::consts::SR_48000
    }
}

impl Session {
    pub fn new() -> Result<Self, Error> {
        Ok(Self)
    }

    pub fn default_output_device(&self) -> Result<session::Device, Error> {
        session_wrap!(Ok(Device), Device(DeviceImpl), CoreAudio)
    }

    pub fn open_output_stream(&self, _device: session::Device) -> Result<session::OutputStream, Error> {
        session_wrap!(Ok(OutputStream), OutputStream(OutputStreamImpl), CoreAudio)
    }
}

unsafe extern "C" fn render(
    refcon: *mut c_void,
    _action_flags: *mut u32,
    _time_stamp: *const c_void,
    _bus_number: u32,
    _number_frames: u32,
    data: *mut AudioBufferList,
) -> i32 {
    let source = &mut *refcon.cast::<Box<dyn Source + Send>>();
    let buffer = &mut (*data).buffers[0];
    if !buffer.data.is_null() {
        let samples = std::slice::from_raw_parts_mut(buffer.data.cast::<f32>(), buffer.data_byte_size as usize / 4);
        let written = source.write_samples(samples).min(samples.len());
        samples[written..].fill(0.0);
    }
    0
}

unsafe fn set<T>(unit: AudioUnit, property: u32, scope: u32, value: &T) -> i32 {
    AudioUnitSetProperty(unit, property, scope, 0, (value as *const T).cast(), std::mem::size_of::<T>() as u32)
}

impl OutputStream {
    /// Plays until the process ends: like the other backends, this never returns while sound plays.
    pub fn play(&self, source: impl Source + Send + 'static) -> Result<(), Error> {
        unsafe {
            let description = AudioComponentDescription {
                component_type: TYPE_OUTPUT,
                component_sub_type: SUBTYPE_REMOTE_IO,
                component_manufacturer: MANUFACTURER_APPLE,
                component_flags: 0,
                component_flags_mask: 0,
            };
            let component = AudioComponentFindNext(ptr::null_mut(), &description);
            if component.is_null() {
                return Err(Error::NoOutputDevice);
            }
            let mut unit: AudioUnit = ptr::null_mut();
            if AudioComponentInstanceNew(component, &mut unit) != 0 {
                return Err(Error::DeviceNotAvailable);
            }

            let format = AudioStreamBasicDescription {
                sample_rate: f64::from(source.sample_rate().get()),
                format_id: FORMAT_LINEAR_PCM,
                format_flags: FORMAT_FLAGS,
                bytes_per_packet: (CHANNELS * 4) as u32,
                frames_per_packet: 1,
                bytes_per_frame: (CHANNELS * 4) as u32,
                channels_per_frame: CHANNELS as u32,
                bits_per_channel: 32,
                reserved: 0,
            };
            // Slices grow to 4096 frames when the screen locks; the default limit would drop them.
            let max_frames: u32 = 4096;
            // Freed only if the unit could not be set up; otherwise the unit uses it for good.
            let refcon = Box::into_raw(Box::new(Box::new(source) as Box<dyn Source + Send>));
            let callback = RenderCallbackStruct { proc_: render, refcon: refcon.cast() };

            let mut status = set(unit, PROPERTY_STREAM_FORMAT, SCOPE_INPUT, &format);
            if status == 0 {
                status = set(unit, PROPERTY_MAX_FRAMES, SCOPE_GLOBAL, &max_frames);
            }
            if status == 0 {
                status = set(unit, PROPERTY_RENDER_CALLBACK, SCOPE_INPUT, &callback);
            }
            if status == 0 {
                status = AudioUnitInitialize(unit);
            }
            if status != 0 {
                eprintln!("[audio] RemoteIO setup failed: {}", status);
                AudioComponentInstanceDispose(unit);
                drop(Box::from_raw(refcon));
                return Err(Error::DeviceNotUsable);
            }

            {
                let mut output = OUTPUT.lock().unwrap_or_else(|e| e.into_inner());
                output.unit = Some(unit as usize);
                if !output.paused {
                    // Not fatal: during a phone call this fails, and `set_paused(false)` retries.
                    let status = AudioOutputUnitStart(unit);
                    if status != 0 {
                        eprintln!("[audio] start failed: {}", status);
                    }
                }
            }
            loop {
                std::thread::park();
            }
        }
    }
}
