//! Streamed Ogg Vorbis background music, played through the emulator's mixer.
//!
//! The game side owns an `Arc<Control>` and the mixer owns the `Voice`; they only share atomics, so
//! nothing here can block the audio thread on the game.

use lewton::{audio::AudioReadError, inside_ogg::OggStreamReader, samples::InterleavedSamples, VorbisError};
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        Arc,
    },
};
use udon::source::{ChannelCount, Sample, SampleRate, Source};

/// Mixer id of every music voice. GM sound ids are never negative.
pub const MIXER_ID: i32 = i32::MIN;

pub struct Control {
    volume: AtomicU32,
    paused: AtomicBool,
    stopped: AtomicBool,
    finished: AtomicBool,
    looping: AtomicBool,
    /// Frames decoded since the start of the song.
    position: AtomicU64,
    sample_rate: AtomicU32,
}

impl Control {
    pub fn new(volume: f32, looping: bool) -> Self {
        Self {
            volume: AtomicU32::new(volume.to_bits()),
            paused: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            looping: AtomicBool::new(looping),
            position: AtomicU64::new(0),
            sample_rate: AtomicU32::new(0),
        }
    }

    /// Linear gain, 0 to 1.
    pub fn set_volume(&self, volume: f32) {
        self.volume.store(volume.to_bits(), Ordering::Release)
    }

    fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Acquire))
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release)
    }

    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn set_looping(&self, looping: bool) {
        self.looping.store(looping, Ordering::Release)
    }

    /// The voice removes itself from the mixer the next time it is asked for samples.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release)
    }

    /// Whether the song was neither stopped nor played to its end.
    pub fn active(&self) -> bool {
        !self.stopped.load(Ordering::Acquire) && !self.finished.load(Ordering::Acquire)
    }

    pub fn position(&self) -> u64 {
        self.position.load(Ordering::Acquire)
    }

    pub fn position_seconds(&self) -> f64 {
        self.position() as f64 / f64::from(self.sample_rate.load(Ordering::Acquire).max(1))
    }
}

/// Decodes an Ogg Vorbis file packet by packet.
pub struct OggStream {
    reader: OggStreamReader<BufReader<File>>,
    channels: ChannelCount,
    sample_rate: SampleRate,
    control: Arc<Control>,
    packet: Vec<Sample>,
    packet_off: usize,
}

impl OggStream {
    pub fn open(path: &Path, control: Arc<Control>) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let reader = OggStreamReader::new(BufReader::new(file)).map_err(|e| e.to_string())?;
        let channels = ChannelCount::new(reader.ident_hdr.audio_channels.into()).ok_or("no channels")?;
        let sample_rate = SampleRate::new(reader.ident_hdr.audio_sample_rate).ok_or("no sample rate")?;
        control.sample_rate.store(sample_rate.get(), Ordering::Release);
        Ok(Self { reader, channels, sample_rate, control, packet: Vec::new(), packet_off: 0 })
    }

    /// Decodes the next packet that has samples in it. False at the end of the song.
    fn next_packet(&mut self) -> bool {
        self.packet.clear();
        self.packet_off = 0;
        loop {
            match self.reader.read_dec_packet_generic::<InterleavedSamples<f32>>() {
                Ok(Some(packet)) if packet.samples.is_empty() => (),
                Ok(Some(packet)) => {
                    self.packet = packet.samples;
                    break true
                },
                // `rewind` goes back to the very first page, in front of the header packets.
                Err(VorbisError::BadAudio(AudioReadError::AudioIsHeader)) => (),
                // A damaged file ends the song instead of the game.
                Ok(None) | Err(_) => break false,
            }
        }
    }

    fn rewind(&mut self) -> bool {
        self.control.position.store(0, Ordering::Release);
        self.reader.seek_absgp_pg(0).is_ok()
    }
}

impl Source for OggStream {
    fn channel_count(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    fn write_samples(&mut self, buffer: &mut [Sample]) -> usize {
        let mut written = 0;
        while written < buffer.len() {
            if self.packet_off == self.packet.len() {
                // The second `next_packet` keeps an empty song from looping forever.
                let more = self.next_packet()
                    || (self.control.looping.load(Ordering::Acquire) && self.rewind() && self.next_packet());
                if !more {
                    break
                }
            }
            let count = (buffer.len() - written).min(self.packet.len() - self.packet_off);
            buffer[written..written + count].copy_from_slice(&self.packet[self.packet_off..self.packet_off + count]);
            self.packet_off += count;
            written += count;
        }
        let frames = written as u64 / u64::from(self.channels.get());
        self.control.position.fetch_add(frames, Ordering::AcqRel);
        written
    }

    fn reset(&mut self) {
        self.packet.clear();
        self.packet_off = 0;
        self.rewind();
    }
}

/// Applies volume, pause and stop to a source already in the mixer's format.
pub struct Voice<S> {
    source: S,
    control: Arc<Control>,
    gain: f32,
}

impl<S: Source> Voice<S> {
    pub fn new(source: S, control: Arc<Control>) -> Self {
        let gain = control.volume();
        Self { source, control, gain }
    }
}

impl<S: Source> Source for Voice<S> {
    fn channel_count(&self) -> ChannelCount {
        self.source.channel_count()
    }

    fn sample_rate(&self) -> SampleRate {
        self.source.sample_rate()
    }

    fn write_samples(&mut self, buffer: &mut [Sample]) -> usize {
        if self.control.stopped.load(Ordering::Acquire) {
            return 0
        }
        if self.control.paused() {
            buffer.fill(0.0);
            return buffer.len()
        }
        let count = self.source.write_samples(buffer);
        if count < buffer.len() {
            self.control.finished.store(true, Ordering::Release);
        }
        // Slide to a new volume over the buffer, so fades done in game steps don't click.
        let channels = usize::from(self.source.channel_count().get());
        let target = self.control.volume();
        let step = (target - self.gain) / (count / channels).max(1) as f32;
        for frame in buffer[..count].chunks_mut(channels) {
            self.gain += step;
            frame.iter_mut().for_each(|sample| *sample *= self.gain);
        }
        self.gain = target;
        count
    }

    fn reset(&mut self) {
        self.source.reset()
    }
}

/// Length of an Ogg Vorbis file in seconds, from its first and last page only.
pub fn length_seconds(path: &Path) -> io::Result<f64> {
    fn invalid() -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, "not an Ogg Vorbis file")
    }
    // The largest possible Ogg page is 65307 bytes.
    const TAIL: u64 = 65536 + 4096;

    let mut file = File::open(path)?;
    let mut head = Vec::new();
    file.by_ref().take(4096).read_to_end(&mut head)?;
    let ident = head.windows(7).position(|w| w == b"\x01vorbis").ok_or_else(invalid)?;
    let rate = head.get(ident + 12..ident + 16).ok_or_else(invalid)?;
    let rate = u32::from_le_bytes(rate.try_into().unwrap());

    let size = file.seek(SeekFrom::End(0))?;
    file.seek(SeekFrom::Start(size.saturating_sub(TAIL)))?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail)?;
    let page = tail.windows(4).rposition(|w| w == b"OggS").ok_or_else(invalid)?;
    let granule = tail.get(page + 6..page + 14).ok_or_else(invalid)?;
    let granule = u64::from_le_bytes(granule.try_into().unwrap());
    if rate == 0 || granule == u64::MAX {
        return Err(invalid())
    }
    Ok(granule as f64 / f64::from(rate))
}

/// Half a second of a quiet 440 Hz stereo tone at 44100 Hz (made with ffmpeg).
#[cfg(test)]
pub(crate) const TEST_OGG: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/tone.ogg");

#[cfg(test)]
mod tests {
    use super::*;

    const FRAMES: usize = 22050;

    fn stream(looping: bool) -> (OggStream, Arc<Control>) {
        let control = Arc::new(Control::new(1.0, looping));
        (OggStream::open(Path::new(TEST_OGG), control.clone()).unwrap(), control)
    }

    #[test]
    fn decodes_whole_song_in_odd_sized_pieces() {
        let (mut ogg, control) = stream(false);
        assert_eq!((ogg.channel_count().get(), ogg.sample_rate().get()), (2, 44100));
        let (mut total, mut peak, mut crossings, mut last) = (0, 0.0f32, 0, 0.0f32);
        let mut buffer = [0.0; 1234];
        loop {
            let count = ogg.write_samples(&mut buffer);
            for frame in buffer[..count].chunks(2) {
                peak = peak.max(frame[0].abs());
                crossings += (last < 0.0 && frame[0] >= 0.0) as u32;
                last = frame[0];
            }
            total += count;
            if count < buffer.len() {
                break
            }
        }
        assert_eq!(total, FRAMES * 2);
        assert_eq!(control.position(), FRAMES as u64);
        assert!((0.05..0.5).contains(&peak), "peak {peak}");
        // 440 Hz for half a second.
        assert!((218..=222).contains(&crossings), "crossings {crossings}");
        assert_eq!(ogg.write_samples(&mut buffer), 0);
    }

    #[test]
    fn loops_without_gap_or_drift() {
        let (mut ogg, _) = stream(true);
        let mut buffer = vec![0.0; FRAMES * 2 * 3];
        assert_eq!(ogg.write_samples(&mut buffer), buffer.len());
        let (first, rest) = buffer.split_at(FRAMES * 2);
        let error = first.iter().zip(rest).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(error < 0.01, "second pass differs by {error}");
    }

    #[test]
    fn voice_follows_volume_pause_and_stop() {
        let (ogg, control) = stream(true);
        let mut voice = Voice::new(ogg, control.clone());
        let peak = |b: &[f32]| b.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let mut buffer = [0.0; 2048];

        voice.write_samples(&mut buffer);
        let full = peak(&buffer);
        control.set_volume(0.5);
        voice.write_samples(&mut buffer); // the slide
        voice.write_samples(&mut buffer);
        assert!((peak(&buffer) / full - 0.5).abs() < 0.1);

        control.set_paused(true);
        let position = control.position();
        assert_eq!(voice.write_samples(&mut buffer), buffer.len());
        assert_eq!((peak(&buffer), control.position()), (0.0, position));
        control.set_paused(false);
        voice.write_samples(&mut buffer);
        assert!(peak(&buffer) > 0.0);

        control.stop();
        assert_eq!(voice.write_samples(&mut buffer), 0);
        assert!(!control.active());
    }

    #[test]
    fn length_and_bad_files() {
        assert!((length_seconds(Path::new(TEST_OGG)).unwrap() - 0.5).abs() < 1e-6);
        let not_ogg = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"));
        assert!(length_seconds(not_ogg).is_err());
        assert!(OggStream::open(not_ogg, Arc::new(Control::new(1.0, true))).is_err());
    }
}
