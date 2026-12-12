use caemu::bus::{Bus, Signal};
use caemu::component::{Component, In, Out};
use caemu::delay::Delay;
use caemu_macro::comp;

use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::Path;
use std::rc::Rc;

/// Half-bit duration for Thomson MO5 1200-baud MFM encoding:
/// 1 full bit = 833 us (1200 Hz), 1 half-bit = 416.5 us (2400 Hz).
pub const MO5_HBIT_US_X2: u32 = 833;
pub const MO5_DEFAULT_RATE_HZ: f32 = 2_000_000.0 / (MO5_HBIT_US_X2 as f32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TapeFormat {
    Empty,
    Mo5K7,
    To7K7Warning,
    Wav,
    Recorded,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TransportState {
    Stopped,
    Playing,
    Recording,
    Rewinding,
    FastForwarding,
}

#[derive(Clone, Debug)]
pub struct TapeFileEntry {
    pub name: String,
    pub file_type: String,
    pub start_hbit: usize,
    #[allow(dead_code)]
    pub byte_offset: usize,
}

struct HBitWriter {
    hbits: Vec<u8>,
    total_hbits: usize,
    polarity: bool,
}

impl HBitWriter {
    fn new() -> Self {
        Self {
            hbits: Vec::new(),
            total_hbits: 0,
            polarity: false,
        }
    }

    #[inline]
    fn put_hbit(&mut self) {
        let idx = self.total_hbits >> 3;
        let bit = self.total_hbits & 7;
        if idx >= self.hbits.len() {
            self.hbits.push(0);
        }
        if self.polarity {
            self.hbits[idx] |= 1 << bit;
        }
        self.total_hbits += 1;
    }

    #[inline]
    fn put_bit(&mut self, bit: bool) {
        if bit {
            self.put_hbit();
            self.polarity = !self.polarity;
            self.put_hbit();
        } else {
            self.put_hbit();
            self.put_hbit();
        }
        self.polarity = !self.polarity;
    }

    #[inline]
    fn put_byte(&mut self, byte: u8) {
        // MO5 tapes store bytes MSB-first with no start or stop bits.
        for shift in (0..8).rev() {
            self.put_bit(((byte >> shift) & 1) != 0);
        }
    }

    fn fill_zero_bits(&mut self, count: usize) {
        for _ in 0..count {
            self.put_bit(false);
        }
    }

    fn fill_01_bytes(&mut self, count: usize) {
        for _ in 0..count {
            self.put_byte(0x01);
        }
    }
}

fn sanitize_ascii_slice(slice: &[u8]) -> String {
    slice
        .iter()
        .map(|&b| {
            if (0x20..0x7F).contains(&b) {
                b as char
            } else {
                '?'
            }
        })
        .collect()
}

fn detect_k7_format(data: &[u8]) -> TapeFormat {
    let limit = data.len().min(64);
    for i in 3..limit {
        if data[i - 3] == 0x01 && data[i - 2] == 0x3C && data[i - 1] == 0x5A && data[i] == 0x00 {
            return TapeFormat::Mo5K7;
        }
        if data[i - 3] == 0xFF && data[i - 2] == 0x01 && data[i - 1] == 0x3C && data[i] == 0x00 {
            return TapeFormat::To7K7Warning;
        }
    }
    if data.is_empty() {
        TapeFormat::Empty
    } else {
        // Non-standard or headerless MO5 raw stream; still encode as MO5 MFM.
        TapeFormat::Mo5K7
    }
}

/// Convert raw `.k7` / `.k5` bytes into a 1200-baud MO5 MFM half-bit stream.
/// Closely follows MAME's `thom_cas.cpp` (`mo5_k5_load`) specification.
fn encode_mo5_k7(data: &[u8]) -> (TapeFormat, Vec<u8>, usize, Vec<TapeFileEntry>) {
    let format = detect_k7_format(data);
    if format == TapeFormat::To7K7Warning {
        eprintln!("Warning: tape image looks like a TO7 cassette rather than MO5");
    }

    let mut w = HBitWriter::new();
    let mut files = Vec::new();
    let size = data.len();
    let mut pos = 0usize;

    let dcmoto = data.starts_with(b"DCMOTO")
        || data.starts_with(b"DCMO5")
        || data.starts_with(b"DCMO6");
    let dcmoto_old = data.len() >= 2 && data[0] == 0xDC && data[1] == 0x01;

    while pos < size {
        // Skip optional DCMOTO / DCMO5 / legacy 0xDC markers
        if dcmoto {
            if data[pos..].starts_with(b"DCMOTO") {
                pos += 6;
            } else if data[pos..].starts_with(b"DCMO") && pos + 5 <= size {
                pos += 5;
            }
        } else if dcmoto_old && data[pos] == 0xDC {
            pos += 1;
        }

        // Count 0x01 sync filler bytes
        let mut sz = 0usize;
        while pos < size && data[pos] == 0x01 {
            pos += 1;
            sz += 1;
        }

        if pos + 4 > size {
            pos -= sz;
            break;
        }

        let typ = data[pos + 2];
        let sz2 = data[pos + 3].wrapping_sub(1) as usize;
        if data[pos] != 0x01 && (data[pos] != 0x3C || data[pos + 1] != 0x5A) {
            pos -= sz;
            break;
        }
        if data[pos] != 0x3C
            || data[pos + 1] != 0x5A
            || (typ != 0x00 && typ != 0x01 && typ != 0xFF)
            || pos + 4 + sz2 > size
        {
            pos -= sz;
            break;
        }

        let block_start = pos;
        let block = &data[pos..pos + 4 + sz2];
        pos += 4 + sz2;

        // 0-bit synchronization leader before block
        if typ == 0x00 || typ == 0xFF {
            w.fill_zero_bits(1200);
        } else {
            w.fill_zero_bits(300);
        }
        w.fill_01_bytes(sz.max(10));

        let block_hbit_start = w.total_hbits;
        if typ == 0x00 && block.len() >= 17 {
            let name8 = sanitize_ascii_slice(&block[4..12]);
            let ext3 = sanitize_ascii_slice(&block[12..15]);
            let file_type = match block[15] {
                0 => "BAS",
                1 => "DAT",
                2 => "BIN",
                _ => "???",
            }
            .to_string();
            files.push(TapeFileEntry {
                name: format!("{}.{}", name8.trim_end(), ext3.trim_end()),
                file_type,
                start_hbit: block_hbit_start,
                byte_offset: block_start,
            });
        }

        for &b in block {
            w.put_byte(b);
        }

        // Post-block 0-filler gap where motor typically cycles
        if typ == 0x00 || typ == 0xFF {
            w.fill_zero_bits(1800);
        }
    }

    // Handle trailing non-standard / custom copy-protected loader blocks
    if pos < size {
        w.fill_zero_bits(1200);
        let mut invalid_jumps = 0usize;

        while pos < size {
            if dcmoto {
                if data[pos..].starts_with(b"DCMOTO") {
                    pos += 6;
                    if pos >= size {
                        break;
                    }
                } else if data[pos..].starts_with(b"DCMO") && pos + 5 <= size {
                    pos += 5;
                    if pos >= size {
                        break;
                    }
                }
            }

            let mut sz = 0usize;
            while pos < size && data[pos] == 0x01 {
                pos += 1;
                sz += 1;
            }

            if pos >= size {
                w.fill_01_bytes(sz);
                break;
            }

            if sz > 6 && invalid_jumps < 10 && pos + 2 < size {
                let in1 = data[pos];
                let in2 = data[pos + 1];
                let in3 = data[pos + 2];
                if in1 == 0x3C && in2 == 0x5A && (in3 == 0x00 || in3 == 0x01 || in3 == 0xFF) {
                    // Hidden regular block: parse remainder as regular blocks if possible
                    let sub_start = pos - sz;
                    if sz > 0 && sub_start < pos {
                        let (_, tail_w, tail_len, _) = encode_mo5_k7_tail_block(&data[sub_start..]);
                        if tail_len > 0 {
                            for hb_idx in 0..tail_len {
                                let bit = ((tail_w[hb_idx >> 3] >> (hb_idx & 7)) & 1) != 0;
                                w.polarity = bit;
                                w.put_hbit();
                            }
                            break;
                        }
                    }
                }
                if (in1 == 0x3C && in2 == 0x5A)
                    || (in1 == 0xC3 && in2 == 0x5A)
                    || (in1 == 0xC3 && in2 == 0x3C)
                    || (in1 == 0x87 && in2 == 0x4A)
                    || (in1 == 0x3C && in2 == 0x55)
                {
                    invalid_jumps += 1;
                    w.fill_zero_bits(1200);
                }
            }

            w.fill_01_bytes(sz);
            w.put_byte(data[pos]);
            pos += 1;
        }
    }

    (format, w.hbits, w.total_hbits, files)
}

fn encode_mo5_k7_tail_block(slice: &[u8]) -> (TapeFormat, Vec<u8>, usize, Vec<TapeFileEntry>) {
    encode_mo5_k7(slice)
}

#[inline]
fn read_u16_le(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

#[inline]
fn read_u32_le(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

/// Parse an uncompressed PCM RIFF/WAVE file into a 1-bit-per-sample bitstream
/// using Schmitt-trigger hysteresis so quiet gaps remain noise-free.
fn parse_wav_to_bitstream(data: &[u8]) -> Result<(u32, Vec<u8>, usize), String> {
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err(String::from("Not a valid RIFF/WAVE file"));
    }

    let mut fmt_info: Option<(u16, u16, u32, u16)> = None;
    let mut pcm_data: Option<&[u8]> = None;

    let mut offset = 12usize;
    while offset + 8 <= data.len() {
        let id = &data[offset..offset + 4];
        let chunk_size = read_u32_le(&data[offset + 4..offset + 8]) as usize;
        let payload_start = offset + 8;
        let payload_end = payload_start.saturating_add(chunk_size).min(data.len());
        let chunk = &data[payload_start..payload_end];

        if id == b"fmt " {
            if chunk.len() < 16 {
                return Err(String::from("Truncated WAV fmt chunk"));
            }
            let audio_format = read_u16_le(&chunk[0..2]);
            let channels = read_u16_le(&chunk[2..4]);
            let sample_rate = read_u32_le(&chunk[4..8]);
            let bits_per_sample = read_u16_le(&chunk[14..16]);
            fmt_info = Some((audio_format, channels, sample_rate, bits_per_sample));
        } else if id == b"data" {
            pcm_data = Some(chunk);
        }

        // RIFF chunks are padded to 2-byte boundaries
        let padded = chunk_size.saturating_add(chunk_size & 1);
        match payload_start.checked_add(padded) {
            Some(next) if next > offset => offset = next,
            _ => break,
        }
    }

    let (audio_format, channels, sample_rate, bits_per_sample) =
        fmt_info.ok_or_else(|| String::from("WAV missing fmt chunk"))?;
    let pcm = pcm_data.ok_or_else(|| String::from("WAV missing data chunk"))?;

    if audio_format != 1 {
        return Err(format!(
            "Unsupported WAV format {} (only uncompressed PCM=1 is supported)",
            audio_format
        ));
    }
    if channels == 0 {
        return Err(String::from("WAV has 0 audio channels"));
    }
    if sample_rate == 0 {
        return Err(String::from("WAV has 0 Hz sample rate"));
    }
    if bits_per_sample != 8 && bits_per_sample != 16 {
        return Err(format!(
            "Unsupported WAV bit depth {}-bit (expected 8 or 16)",
            bits_per_sample
        ));
    }

    let bytes_per_sample = (bits_per_sample / 8) as usize;
    let frame_stride = bytes_per_sample * (channels as usize);
    let total_frames = pcm.len() / frame_stride;
    if total_frames == 0 {
        return Err(String::from("WAV data chunk contains 0 audio frames"));
    }

    let mut bits = vec![0u8; (total_frames + 7) >> 3];
    let mut level = true; // idle high

    for frame_idx in 0..total_frames {
        let base = frame_idx * frame_stride;
        match bits_per_sample {
            8 => {
                let v = pcm[base];
                if v >= 132 {
                    level = true;
                } else if v <= 124 {
                    level = false;
                }
            }
            16 => {
                let v = i16::from_le_bytes([pcm[base], pcm[base + 1]]);
                if v >= 512 {
                    level = true;
                } else if v <= -512 {
                    level = false;
                }
            }
            _ => unreachable!(),
        }
        if level {
            bits[frame_idx >> 3] |= 1 << (frame_idx & 7);
        }
    }

    Ok((sample_rate, bits, total_frames))
}

pub struct CassetteState {
    pub loaded: bool,
    pub filename: String,
    pub format: TapeFormat,
    pub files: Vec<TapeFileEntry>,
    hbits: Vec<u8>,
    pub total_hbits: usize,
    pub pos_hbit: usize,
    pub transport: TransportState,
    pub paused: bool,
    pub motor_on: bool,
    pub reel_angle: f32,
    pub audio_level: bool,
    pub turbo_mode: bool,
    pub tape_audio: bool,
    pub dirty_recording: bool,
    pub recorded_bytes: Vec<u8>,
    pub sample_rate_hz: f32,
    pub monitor_bytes: [u8; 16],
    pub monitor_len: usize,

    step_num: u64,
    step_den: u64,
    last_clk: Signal,
    last_out: Option<Signal>,
    hbit_accum: u64,
    prev_motor: bool,

    // Playback MFM byte monitor state
    mon_last_bit: bool,
    mon_seen_edge: bool,
    mon_cycles_since_edge: u32,
    mon_half_one: bool,
    mon_shift: u8,
    mon_bits: u8,

    // Recording edge decoder state
    last_data_in: Option<Signal>,
    rec_seen_edge: bool,
    rec_cycles_since_edge: u32,
    rec_half_one: bool,
    rec_shift: u8,
    rec_bits: u8,
    rec_hbit_accum: u32,
}

impl CassetteState {
    pub fn new() -> Self {
        Self {
            loaded: false,
            filename: String::from("(No tape inserted)"),
            format: TapeFormat::Empty,
            files: Vec::new(),
            hbits: Vec::new(),
            total_hbits: 0,
            pos_hbit: 0,
            transport: TransportState::Stopped,
            paused: false,
            motor_on: false,
            reel_angle: 0.0,
            audio_level: false,
            turbo_mode: true,
            tape_audio: false,
            dirty_recording: false,
            recorded_bytes: Vec::new(),
            sample_rate_hz: MO5_DEFAULT_RATE_HZ,
            monitor_bytes: [0u8; 16],
            monitor_len: 0,
            step_num: 2,
            step_den: MO5_HBIT_US_X2 as u64,
            last_clk: Signal::ZERO,
            last_out: None,
            hbit_accum: 0,
            prev_motor: false,
            mon_last_bit: false,
            mon_seen_edge: false,
            mon_cycles_since_edge: 0,
            mon_half_one: false,
            mon_shift: 0,
            mon_bits: 0,
            last_data_in: None,
            rec_seen_edge: false,
            rec_cycles_since_edge: 0,
            rec_half_one: false,
            rec_shift: 0,
            rec_bits: 0,
            rec_hbit_accum: 0,
        }
    }

    fn reset_default_k7_rate(&mut self) {
        self.step_num = 2;
        self.step_den = MO5_HBIT_US_X2 as u64;
        self.sample_rate_hz = MO5_DEFAULT_RATE_HZ;
    }

    pub fn load_k7(&mut self, data: &[u8], filename: String) {
        let (format, hbits, total_hbits, files) = encode_mo5_k7(data);
        self.loaded = true;
        self.filename = filename;
        self.format = format;
        self.files = files;
        self.hbits = hbits;
        self.total_hbits = total_hbits;
        self.pos_hbit = 0;
        self.transport = TransportState::Stopped;
        self.paused = false;
        self.hbit_accum = 0;
        self.reel_angle = 0.0;
        self.dirty_recording = false;
        self.recorded_bytes.clear();
        self.reset_default_k7_rate();
        self.reset_rec_decoder();
        self.reset_monitor();
    }

    pub fn load_wav(&mut self, data: &[u8], filename: String) -> Result<u32, String> {
        let (sample_rate, bits, total_frames) = parse_wav_to_bitstream(data)?;
        self.loaded = true;
        self.filename = filename;
        self.format = TapeFormat::Wav;
        self.files.clear();
        self.hbits = bits;
        self.total_hbits = total_frames;
        self.pos_hbit = 0;
        self.transport = TransportState::Stopped;
        self.paused = false;
        self.hbit_accum = 0;
        self.reel_angle = 0.0;
        self.dirty_recording = false;
        self.recorded_bytes.clear();
        self.step_num = sample_rate as u64;
        self.step_den = 1_000_000;
        self.sample_rate_hz = sample_rate as f32;
        self.reset_rec_decoder();
        self.reset_monitor();
        Ok(sample_rate)
    }

    pub fn load_tape_auto(&mut self, data: &[u8], filename: String) -> Result<(), String> {
        let is_wav_hdr =
            data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WAVE";
        let is_wav_ext = filename.to_ascii_lowercase().ends_with(".wav");
        if is_wav_hdr || is_wav_ext {
            self.load_wav(data, filename)?;
        } else {
            self.load_k7(data, filename);
        }
        Ok(())
    }

    pub fn insert_blank(&mut self) {
        self.loaded = true;
        self.filename = String::from("BLANK.k7");
        self.format = TapeFormat::Recorded;
        self.files.clear();
        self.hbits.clear();
        self.total_hbits = 0;
        self.pos_hbit = 0;
        self.transport = TransportState::Stopped;
        self.paused = false;
        self.hbit_accum = 0;
        self.reel_angle = 0.0;
        self.dirty_recording = false;
        self.recorded_bytes.clear();
        self.reset_default_k7_rate();
        self.reset_rec_decoder();
        self.reset_monitor();
    }

    pub fn eject(&mut self) {
        self.loaded = false;
        self.filename = String::from("(No tape inserted)");
        self.format = TapeFormat::Empty;
        self.files.clear();
        self.hbits.clear();
        self.total_hbits = 0;
        self.pos_hbit = 0;
        self.transport = TransportState::Stopped;
        self.paused = false;
        self.hbit_accum = 0;
        self.audio_level = false;
        self.dirty_recording = false;
        self.recorded_bytes.clear();
        self.reset_default_k7_rate();
        self.reset_rec_decoder();
        self.reset_monitor();
    }

    fn reset_monitor(&mut self) {
        self.monitor_len = 0;
        self.mon_last_bit = false;
        self.mon_seen_edge = false;
        self.mon_cycles_since_edge = 0;
        self.mon_half_one = false;
        self.mon_shift = 0;
        self.mon_bits = 0;
    }

    fn push_monitor_byte(&mut self, byte: u8) {
        if self.monitor_len < self.monitor_bytes.len() {
            self.monitor_bytes[self.monitor_len] = byte;
            self.monitor_len += 1;
        } else {
            self.monitor_bytes.copy_within(1.., 0);
            self.monitor_bytes[15] = byte;
        }
    }

    fn reset_rec_decoder(&mut self) {
        self.last_data_in = None;
        self.rec_seen_edge = false;
        self.rec_cycles_since_edge = 0;
        self.rec_half_one = false;
        self.rec_shift = 0;
        self.rec_bits = 0;
        self.rec_hbit_accum = 0;
    }

    #[inline]
    pub fn get_hbit(&self, idx: usize) -> bool {
        if idx >= self.total_hbits {
            return false;
        }
        ((self.hbits[idx >> 3] >> (idx & 7)) & 1) != 0
    }

    #[inline]
    fn set_hbit(&mut self, idx: usize, val: bool) {
        let byte_idx = idx >> 3;
        let bit = idx & 7;
        while byte_idx >= self.hbits.len() {
            self.hbits.push(0);
        }
        if val {
            self.hbits[byte_idx] |= 1 << bit;
        } else {
            self.hbits[byte_idx] &= !(1 << bit);
        }
        if idx >= self.total_hbits {
            self.total_hbits = idx + 1;
        }
    }

    pub fn press_play(&mut self) {
        if !self.loaded {
            return;
        }
        if self.pos_hbit >= self.total_hbits && self.total_hbits > 0 {
            self.pos_hbit = 0;
        }
        self.transport = TransportState::Playing;
    }

    pub fn press_rec(&mut self) {
        if !self.loaded {
            self.insert_blank();
        }
        self.transport = TransportState::Recording;
        self.format = TapeFormat::Recorded;
        self.reset_rec_decoder();
        self.reset_monitor();
    }

    pub fn press_rew(&mut self) {
        if !self.loaded {
            return;
        }
        self.transport = if self.transport == TransportState::Rewinding {
            TransportState::Stopped
        } else {
            TransportState::Rewinding
        };
    }

    pub fn press_ff(&mut self) {
        if !self.loaded {
            return;
        }
        self.transport = if self.transport == TransportState::FastForwarding {
            TransportState::Stopped
        } else {
            TransportState::FastForwarding
        };
    }

    pub fn press_stop_eject(&mut self) {
        if !self.loaded {
            self.insert_blank();
            return;
        }
        if self.transport != TransportState::Stopped {
            self.transport = TransportState::Stopped;
            self.paused = false;
            self.audio_level = false;
        } else {
            self.eject();
        }
    }

    pub fn toggle_pause(&mut self) {
        if !self.loaded {
            return;
        }
        self.paused = !self.paused;
        if self.paused {
            self.audio_level = false;
        }
    }

    pub fn rewind_to_start(&mut self) {
        self.pos_hbit = 0;
        self.hbit_accum = 0;
        self.reel_angle = 0.0;
        self.reset_monitor();
    }

    pub fn seek_fraction(&mut self, frac: f32) {
        if !self.loaded || self.total_hbits == 0 {
            return;
        }
        let clamped = frac.clamp(0.0, 1.0);
        self.pos_hbit = ((clamped * self.total_hbits as f32) as usize).min(self.total_hbits);
        self.hbit_accum = 0;
        self.reel_angle = clamped * 40.0;
        self.reset_monitor();
    }

    /// Step manual UI fast-forward / rewind once per 50 Hz frame.
    pub fn step_ui_transport(&mut self) {
        if !self.loaded || self.paused {
            return;
        }
        // ~30x tape speed at 50 Hz
        let scrub = ((self.sample_rate_hz * 30.0 / 50.0) as usize).max(1);
        match self.transport {
            TransportState::Rewinding => {
                if self.pos_hbit > scrub {
                    self.pos_hbit -= scrub;
                    self.reel_angle -= 0.45;
                } else {
                    self.pos_hbit = 0;
                    self.transport = TransportState::Stopped;
                }
            }
            TransportState::FastForwarding => {
                if self.pos_hbit + scrub < self.total_hbits {
                    self.pos_hbit += scrub;
                    self.reel_angle += 0.45;
                } else {
                    self.pos_hbit = self.total_hbits;
                    self.transport = TransportState::Stopped;
                }
            }
            _ => {}
        }
    }

    pub fn current_time_secs(&self) -> f32 {
        if self.sample_rate_hz <= 0.0 {
            0.0
        } else {
            self.pos_hbit as f32 / self.sample_rate_hz
        }
    }

    pub fn total_time_secs(&self) -> f32 {
        if self.sample_rate_hz <= 0.0 {
            0.0
        } else {
            self.total_hbits as f32 / self.sample_rate_hz
        }
    }

    pub fn progress(&self) -> f32 {
        if self.total_hbits == 0 {
            0.0
        } else {
            (self.pos_hbit as f32 / self.total_hbits as f32).clamp(0.0, 1.0)
        }
    }

    pub fn current_file_label(&self) -> Option<&TapeFileEntry> {
        self.files
            .iter()
            .rfind(|f| f.start_hbit <= self.pos_hbit + 4096)
            .or_else(|| self.files.first())
    }

    /// Sample 1-bit flux levels evenly across a time window centered on `pos_hbit`.
    pub fn sample_flux_window(&self, out_levels: &mut [bool], window_secs: f32) -> bool {
        if !self.loaded || self.total_hbits == 0 || self.sample_rate_hz <= 0.0 || out_levels.is_empty()
        {
            return false;
        }
        let total_samples = (window_secs * self.sample_rate_hz).max(2.0);
        let half = total_samples * 0.5;
        let center = self.pos_hbit as f32;
        let n = out_levels.len() as f32;
        for (i, slot) in out_levels.iter_mut().enumerate() {
            let pos_f = center - half + ((i as f32 + 0.5) / n) * total_samples;
            if pos_f < 0.0 || pos_f >= self.total_hbits as f32 {
                *slot = true;
            } else {
                *slot = self.get_hbit(pos_f as usize);
            }
        }
        true
    }

    /// Measure edge-to-edge pulse widths (in microseconds, 50..=1500 us) around `pos_hbit`.
    pub fn measure_local_pulses_us(&self, window_secs: f32, out_pulses: &mut Vec<u16>) {
        out_pulses.clear();
        if !self.loaded || self.total_hbits < 2 || self.sample_rate_hz <= 0.0 {
            return;
        }
        let half_samples = ((window_secs * 0.5 * self.sample_rate_hz) as usize).max(1);
        let start = self.pos_hbit.saturating_sub(half_samples);
        let end = (self.pos_hbit + half_samples).min(self.total_hbits);
        if end <= start + 1 {
            return;
        }

        let mut prev = self.get_hbit(start);
        let mut run_samples = 1usize;
        for idx in (start + 1)..end {
            let cur = self.get_hbit(idx);
            if cur == prev {
                run_samples += 1;
            } else {
                let us = ((run_samples as f32) * 1_000_000.0 / self.sample_rate_hz).round() as u32;
                if (50..=1500).contains(&us) {
                    out_pulses.push(us as u16);
                }
                prev = cur;
                run_samples = 1;
            }
        }
    }

    pub fn save_recorded_k7(&mut self, path: &Path) -> io::Result<usize> {
        fs::write(path, &self.recorded_bytes)?;
        self.dirty_recording = false;
        Ok(self.recorded_bytes.len())
    }

    fn decode_mfm_edge(dt_us: u32, half_one: &mut bool) -> Result<Option<bool>, ()> {
        if (200..=625).contains(&dt_us) {
            if !*half_one {
                *half_one = true;
                Ok(None)
            } else {
                *half_one = false;
                Ok(Some(true))
            }
        } else if (626..=1250).contains(&dt_us) {
            *half_one = false;
            Ok(Some(false))
        } else {
            *half_one = false;
            Err(())
        }
    }

    fn step_playback_monitor_1us(&mut self, bit: bool) {
        self.mon_cycles_since_edge = self.mon_cycles_since_edge.saturating_add(1);
        if self.mon_seen_edge {
            if bit != self.mon_last_bit {
                let dt = self.mon_cycles_since_edge;
                self.mon_cycles_since_edge = 0;
                self.mon_last_bit = bit;
                match Self::decode_mfm_edge(dt, &mut self.mon_half_one) {
                    Ok(Some(decoded_bit)) => {
                        self.mon_shift = (self.mon_shift << 1) | u8::from(decoded_bit);
                        self.mon_bits += 1;
                        if self.mon_bits == 8 {
                            self.push_monitor_byte(self.mon_shift);
                            self.mon_shift = 0;
                            self.mon_bits = 0;
                        }
                    }
                    Ok(None) => {}
                    Err(()) => {
                        self.mon_shift = 0;
                        self.mon_bits = 0;
                    }
                }
            }
        } else {
            self.mon_seen_edge = true;
            self.mon_last_bit = bit;
            self.mon_cycles_since_edge = 0;
        }
    }

    fn push_recorded_bit(&mut self, bit: bool) {
        self.rec_shift = (self.rec_shift << 1) | u8::from(bit);
        self.rec_bits += 1;
        if self.rec_bits == 8 {
            let byte = self.rec_shift;
            self.recorded_bytes.push(byte);
            self.push_monitor_byte(byte);
            self.dirty_recording = true;
            self.rec_shift = 0;
            self.rec_bits = 0;
        }
    }

    fn step_record_1us(&mut self, data_in: Signal) {
        self.rec_cycles_since_edge = self.rec_cycles_since_edge.saturating_add(1);

        if let Some(prev) = self.last_data_in {
            if data_in != prev && data_in != Signal::HIGH {
                if self.rec_seen_edge {
                    let dt = self.rec_cycles_since_edge;
                    match Self::decode_mfm_edge(dt, &mut self.rec_half_one) {
                        Ok(Some(bit)) => self.push_recorded_bit(bit),
                        Ok(None) => {}
                        Err(()) => {
                            self.rec_bits = 0;
                            self.rec_shift = 0;
                        }
                    }
                } else {
                    self.rec_seen_edge = true;
                }
                self.rec_cycles_since_edge = 0;
            }
        }
        if data_in != Signal::HIGH {
            self.last_data_in = Some(data_in);
        }

        self.rec_hbit_accum += 2;
        if self.rec_hbit_accum >= MO5_HBIT_US_X2 {
            self.rec_hbit_accum -= MO5_HBIT_US_X2;
            let val = data_in == Signal::ONE;
            let idx = self.pos_hbit;
            self.set_hbit(idx, val);
            self.pos_hbit += 1;
            self.reel_angle += 0.012;
            self.audio_level = val;
        }
    }
}

impl Default for CassetteState {
    fn default() -> Self {
        Self::new()
    }
}

/// Pin-accurate Thomson MO5 LEP cassette interface:
/// - `clk`: 1 MHz `E` clock from Gate Array
/// - `motor`: PIA `CA2` (active low: `Signal::ZERO` = motor ON)
/// - `data_in`: PIA `PA6` (cassette write data from MO5)
/// - `data_out`: PIA `PA7` (cassette read data to MO5)
#[comp]
pub struct MO5Cassette {
    clk: In<1>,
    motor: In<2>,
    data_in: In<3>,
    data_out: Out<4>,

    pub state: CassetteState,
}

impl MO5Cassette {
    fn set_data_out_cached(&mut self, sig: Signal) {
        if self.state.last_out != Some(sig) {
            self.state.last_out = Some(sig);
            self.data_out.set(sig);
        }
    }
}

impl Component for MO5Cassette {
    fn eval(&mut self) -> Delay {
        let clk = self.clk.get();
        let motor_on = self.motor.get() == Signal::ZERO;
        self.state.motor_on = motor_on;

        let rising = self.state.last_clk == Signal::ZERO && clk == Signal::ONE;
        if clk != Signal::HIGH {
            self.state.last_clk = clk;
        }

        if !rising {
            if self.state.last_out.is_none() {
                self.set_data_out_cached(Signal::ONE);
            }
            return Delay::from_nanos(15);
        }

        // Small rewind (~0.10s) when motor engages on synthetic K7 streams so Monitor catches the 0-bit sync leader cleanly.
        if !self.state.prev_motor
            && motor_on
            && self.state.transport == TransportState::Playing
            && !self.state.paused
            && self.state.format != TapeFormat::Wav
            && self.state.pos_hbit > 240
        {
            self.state.pos_hbit -= 240;
            self.state.hbit_accum = 0;
        }
        self.state.prev_motor = motor_on;

        if self.state.loaded && !self.state.paused && motor_on {
            match self.state.transport {
                TransportState::Playing => {
                    if self.state.pos_hbit < self.state.total_hbits {
                        let bit = self.state.get_hbit(self.state.pos_hbit);
                        self.state.audio_level = bit;
                        self.state.step_playback_monitor_1us(bit);
                        self.set_data_out_cached(if bit { Signal::ONE } else { Signal::ZERO });

                        self.state.hbit_accum += self.state.step_num;
                        while self.state.hbit_accum >= self.state.step_den {
                            self.state.hbit_accum -= self.state.step_den;
                            self.state.pos_hbit += 1;
                            self.state.reel_angle += 28.8 / self.state.sample_rate_hz;
                            if self.state.pos_hbit >= self.state.total_hbits {
                                self.state.transport = TransportState::Stopped;
                                self.state.audio_level = false;
                                break;
                            }
                        }
                    } else {
                        self.state.transport = TransportState::Stopped;
                        self.state.audio_level = false;
                        self.set_data_out_cached(Signal::ONE);
                    }
                    return Delay::from_nanos(15);
                }
                TransportState::Recording => {
                    let din = self.data_in.get();
                    self.state.step_record_1us(din);
                    self.set_data_out_cached(Signal::ONE);
                    return Delay::from_nanos(15);
                }
                _ => {}
            }
        }

        self.state.audio_level = false;
        self.set_data_out_cached(Signal::ONE);
        Delay::from_nanos(15)
    }
}

#[cfg(test)]
pub fn build_synthetic_mo5_k7(name: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0x01u8; 16];

    // Header block (type 0x00)
    let mut hdr = Vec::new();
    hdr.push(0x3C);
    hdr.push(0x5A);
    hdr.push(0x00);
    hdr.push(0x11); // size byte = payload_len + 1 => 16 + 1 = 0x11 (includes 1-byte checksum)
    let mut name8 = [b' '; 8];
    for (i, b) in name.bytes().take(8).enumerate() {
        name8[i] = b;
    }
    hdr.extend_from_slice(&name8);
    hdr.extend_from_slice(b"BAS");
    hdr.push(0x00); // BASIC
    hdr.push(0x00); // ASCII/normal
    hdr.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);
    let hdr_sum: u8 = hdr[4..].iter().fold(0u8, |acc, &x| acc.wrapping_add(x));
    hdr.push(0u8.wrapping_sub(hdr_sum));
    out.extend_from_slice(&hdr);

    out.extend(std::iter::repeat(0x01u8).take(16));

    // Data block (type 0x01)
    let mut blk = Vec::new();
    blk.push(0x3C);
    blk.push(0x5A);
    blk.push(0x01);
    blk.push((payload.len() + 2) as u8);
    blk.extend_from_slice(payload);
    let blk_sum: u8 = blk[4..].iter().fold(0u8, |acc, &x| acc.wrapping_add(x));
    blk.push(0u8.wrapping_sub(blk_sum));
    out.extend_from_slice(&blk);

    out.extend(std::iter::repeat(0x01u8).take(16));

    // EOF block (type 0xFF)
    out.extend_from_slice(&[0x3C, 0x5A, 0xFF, 0x02, 0x00]);
    out
}

#[cfg(test)]
pub fn build_wav_pcm(
    sample_rate: u32,
    channels: u16,
    bits_per_sample: u16,
    pcm_payload: &[u8],
    include_junk_chunk: bool,
) -> Vec<u8> {
    let junk: &[u8] = if include_junk_chunk { b"JUNK\x04\x00\x00\x00TEST" } else { b"" };
    let block_align = channels * (bits_per_sample / 8);
    let byte_rate = sample_rate * (block_align as u32);
    let riff_size = 4 + (8 + 16) + junk.len() + 8 + pcm_payload.len();

    let mut wav = Vec::with_capacity(8 + riff_size);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(riff_size as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVE");

    if include_junk_chunk {
        wav.extend_from_slice(junk);
    }

    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&bits_per_sample.to_le_bytes());

    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(pcm_payload.len() as u32).to_le_bytes());
    wav.extend_from_slice(pcm_payload);
    wav
}

#[cfg(test)]
pub fn k7_to_test_wav(k7: &[u8], sample_rate: u32) -> Vec<u8> {
    let (_, hbits, total_hbits, _) = encode_mo5_k7(k7);
    let total_samples = ((total_hbits as u64) * 833 * (sample_rate as u64) / 2_000_000) as usize + 64;
    let mut pcm = Vec::with_capacity(total_samples);
    for s in 0..total_samples {
        let hbit_idx = ((s as u64) * 2_000_000 / ((sample_rate as u64) * 833)) as usize;
        let bit = if hbit_idx < total_hbits {
            ((hbits[hbit_idx >> 3] >> (hbit_idx & 7)) & 1) != 0
        } else {
            true
        };
        pcm.push(if bit { 255u8 } else { 0u8 });
    }
    build_wav_pcm(sample_rate, 1, 8, &pcm, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use caemu::board::Board;
    use caemu::tester::{ProbeInput, ProbeOutput};

    fn decode_hbits_to_bytes(hbits: &[u8], total_hbits: usize) -> Vec<u8> {
        let get = |i: usize| ((hbits[i >> 3] >> (i & 7)) & 1) != 0;
        let mut bytes = Vec::new();
        let mut i = 0;
        let mut cur_byte = 0u8;
        let mut bit_count = 0u8;

        // Exact half-bit cell decoding from cell 0
        while i + 1 < total_hbits {
            let bit = get(i) != get(i + 1);
            cur_byte = (cur_byte << 1) | u8::from(bit);
            bit_count += 1;
            if bit_count == 8 {
                bytes.push(cur_byte);
                cur_byte = 0;
                bit_count = 0;
            }
            i += 2;
        }
        bytes
    }

    #[test]
    fn mo5_k7_encoding_and_directory_test() {
        let k7 = build_synthetic_mo5_k7("HELLO", b"10 PRINT \"HI\"\r");
        let (fmt, hbits, total, files) = encode_mo5_k7(&k7);
        assert_eq!(fmt, TapeFormat::Mo5K7);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "HELLO.BAS");
        assert_eq!(files[0].file_type, "BAS");

        // Verify MSB-first MFM bit encoding decodes back to the exact block sequence
        let decoded = decode_hbits_to_bytes(&hbits, total);
        let pos = decoded
            .windows(4)
            .position(|w| w == [0x3C, 0x5A, 0x00, 0x11])
            .expect("Header block should decode cleanly");
        assert_eq!(&decoded[pos + 4..pos + 12], b"HELLO   ");
        assert_eq!(&decoded[pos + 12..pos + 15], b"BAS");

        // Verify DCMOTO prefix stripping
        let mut dcm = b"DCMOTO".to_vec();
        dcm.extend_from_slice(&k7);
        let (fmt2, _, _, files2) = encode_mo5_k7(&dcm);
        assert_eq!(fmt2, TapeFormat::Mo5K7);
        assert_eq!(files2.len(), 1);
        assert_eq!(files2[0].name, "HELLO.BAS");

        // Verify TO7 detection warning
        let to7 = [0xFF, 0x01, 0x3C, 0x00, 0x04, b'T', b'O', b'7', 0x00];
        assert_eq!(detect_k7_format(&to7), TapeFormat::To7K7Warning);
    }

    #[test]
    fn mo5_cassette_record_roundtrip_test() {
        let mut board = Board::new();
        let cas = MO5Cassette::new();
        let cp = cas.borrow().get_pins();

        let clk = ProbeInput::new();
        let motor = ProbeInput::new();
        let data_in = ProbeInput::new();
        let data_out = ProbeOutput::new();

        let s_cas = board.socket(cp.len());
        let s_clk = board.socket(1);
        let s_mot = board.socket(1);
        let s_din = board.socket(1);
        let s_dout = board.socket(1);

        s_clk.pin(1).connect(&s_cas.pin(cp.clk[0]));
        s_mot.pin(1).connect(&s_cas.pin(cp.motor[0]));
        s_din.pin(1).connect(&s_cas.pin(cp.data_in[0]));
        s_dout.pin(1).connect(&s_cas.pin(cp.data_out[0]));

        let mut wb = board.wire();
        wb.plug(cas.clone()).into(s_cas);
        wb.plug(clk.clone()).into(s_clk);
        wb.plug(motor.clone()).into(s_mot);
        wb.plug(data_in.clone()).into(s_din);
        wb.plug(data_out).into(s_dout);
        let mut cb = wb.complete();

        let test_bytes = [0x01u8, 0x3C, 0x5A, 0xA5, 0x00, 0xFF];
        let mut writer = HBitWriter::new();
        // First bit edge establishes bit-clock reference; 16 subsequent zeros align byte framing.
        writer.fill_zero_bits(17);
        for &b in &test_bytes {
            writer.put_byte(b);
        }
        writer.fill_zero_bits(2);

        cas.borrow_mut().state.insert_blank();
        cas.borrow_mut().state.press_rec();
        motor.borrow_mut().set(Signal::ZERO);

        let mut time_ns = 0u64;
        let mut accum = 0u32;
        let mut hb_idx = 0usize;
        while hb_idx < writer.total_hbits {
            let level = ((writer.hbits[hb_idx >> 3] >> (hb_idx & 7)) & 1) != 0;
            data_in
                .borrow_mut()
                .set(if level { Signal::ONE } else { Signal::ZERO });

            clk.borrow_mut().set(Signal::ZERO);
            cb.move_time(Delay::from_nanos(time_ns));
            cb.eval();
            time_ns += 500;

            clk.borrow_mut().set(Signal::ONE);
            cb.move_time(Delay::from_nanos(time_ns));
            cb.eval();
            time_ns += 500;

            accum += 2;
            if accum >= MO5_HBIT_US_X2 {
                accum -= MO5_HBIT_US_X2;
                hb_idx += 1;
            }
        }

        let rec = &cas.borrow().state.recorded_bytes;
        assert!(
            rec.windows(test_bytes.len()).any(|w| w == test_bytes),
            "Recorded bytes {:?} did not contain expected {:?}",
            rec,
            test_bytes
        );
    }

    #[test]
    fn mo5_wav_8bit_and_16bit_loading_test() {
        // 8-bit unsigned mono with JUNK chunk + mild silence noise around 128 that should be ignored by hysteresis
        let pcm8 = vec![128u8, 129, 127, 255, 255, 0, 0, 129, 255];
        let wav8 = build_wav_pcm(44_100, 1, 8, &pcm8, true);
        let mut cas = CassetteState::new();
        cas.load_tape_auto(&wav8, String::from("test8.wav")).unwrap();
        assert_eq!(cas.format, TapeFormat::Wav);
        assert_eq!(cas.sample_rate_hz, 44_100.0);
        assert_eq!(cas.total_hbits, pcm8.len());
        // Idle starts high (true); 128/129/127 stay high; 255 -> true; 0 -> false; 129 stays false; 255 -> true
        assert!(cas.get_hbit(0));
        assert!(cas.get_hbit(2));
        assert!(cas.get_hbit(3));
        assert!(!cas.get_hbit(5));
        assert!(!cas.get_hbit(7));
        assert!(cas.get_hbit(8));

        // 16-bit signed stereo at 22050 Hz (channel 0 determines bitstream; channel 1 is inverse)
        let samples16: [(i16, i16); 6] = [
            (0, -10000),
            (12000, -12000),
            (-12000, 12000),
            (-100, 12000),
            (12000, -12000),
            (0, 0),
        ];
        let mut pcm16 = Vec::with_capacity(samples16.len() * 4);
        for (l, r) in samples16 {
            pcm16.extend_from_slice(&l.to_le_bytes());
            pcm16.extend_from_slice(&r.to_le_bytes());
        }
        let wav16 = build_wav_pcm(22_050, 2, 16, &pcm16, false);
        cas.load_tape_auto(&wav16, String::from("test16.wav")).unwrap();
        assert_eq!(cas.format, TapeFormat::Wav);
        assert_eq!(cas.sample_rate_hz, 22_050.0);
        assert_eq!(cas.total_hbits, 6);
        assert!(cas.get_hbit(0));
        assert!(cas.get_hbit(1));
        assert!(!cas.get_hbit(2));
        assert!(!cas.get_hbit(3)); // -100 stays low due to hysteresis
        assert!(cas.get_hbit(4));
        assert!(cas.get_hbit(5));
    }

    #[test]
    fn mo5_flux_window_and_pulse_histogram_test() {
        let k7 = build_synthetic_mo5_k7("HELLO", b"10 PRINT \"HI\"\r");
        let mut cas = CassetteState::new();
        cas.load_k7(&k7, String::from("hello.k7"));
        // Seek into the encoded header/data region where both 416 us (1) and 833 us (0) pulses appear
        cas.pos_hbit = cas.files[0].start_hbit;

        let mut levels = [false; 64];
        assert!(cas.sample_flux_window(&mut levels, 0.012));
        assert!(levels.iter().any(|&b| b));
        assert!(levels.iter().any(|&b| !b));

        let mut pulses = Vec::new();
        cas.measure_local_pulses_us(0.150, &mut pulses);
        assert!(pulses.iter().any(|&us| (380..=450).contains(&us)));
        assert!(pulses.iter().any(|&us| (780..=880).contains(&us)));

        // Faster ~2000-baud synthetic WAV (250 us / 500 us pulses at 40 kHz)
        let mut pcm = Vec::new();
        for n in 0..40 {
            let level = if n % 2 == 0 { 255u8 } else { 0u8 };
            let count = if n % 3 == 0 { 20 } else { 10 }; // 500 us or 250 us at 40 kHz
            pcm.extend(std::iter::repeat(level).take(count));
        }
        let wav = build_wav_pcm(40_000, 1, 8, &pcm, false);
        cas.load_tape_auto(&wav, String::from("turbo.wav")).unwrap();
        cas.seek_fraction(0.5);
        cas.measure_local_pulses_us(0.020, &mut pulses);
        assert!(pulses.iter().any(|&us| (220..=280).contains(&us)));
        assert!(pulses.iter().any(|&us| (470..=530).contains(&us)));
    }
}
