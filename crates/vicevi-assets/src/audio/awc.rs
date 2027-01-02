//! Clean-room `AWC` (`ADAT`) audio container reader, exporter, and replacer
//! strictly following verified `FORMAT.md` ("AWC sounds").

use crate::{AssetError, AssetResult};
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use ogg::writing::{PacketWriteEndInfo, PacketWriter};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

pub const CODEC_PCM16: u8 = 0x00;
pub const CODEC_FOURIER_IR: u8 = 0x02;
pub const CODEC_XMA2: u8 = 0x05;
pub const CODEC_OPUS: u8 = 0x0B;

pub const TAG_DATA: u8 = 0x55;
pub const TAG_FORMAT: u8 = 0x76;
pub const TAG_MUSIC_FORMAT: u8 = 0x48;
pub const TAG_SEEK: u8 = 0xA3;
pub const TAG_PEAKS: u8 = 0x36;
pub const TAG_MARKERS: u8 = 0xBD;

/// Verified retail Opus encoder delay expected in Ogg Opus `OpusHead` pre-skip.
pub const OPUS_PRE_SKIP: u16 = 312;
const OPUS_PAGE_SIZE: usize = 2048;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AwcTag {
    pub tag_type: u8,
    pub offset: u32,
    pub size: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AwcStream {
    pub index: usize,
    pub id: u32,
    pub tags: Vec<AwcTag>,
    pub codec: u8,
    pub sample_rate: u16,
    pub samples: u32,
    pub loop_start: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AwcStreamSummary {
    pub index: usize,
    pub id: u32,
    pub codec_name: String,
    pub codec_id: u8,
    pub sample_rate: u16,
    pub samples: u32,
    pub duration_secs: f32,
    pub export_ext: String,
    pub waveform_peaks: Vec<f32>,
}

#[derive(Debug, Clone)]
pub struct AwcContainer {
    pub flags: u32,
    pub streams: Vec<AwcStream>,
    raw: Vec<u8>,
}

fn rd16(b: &[u8], o: usize) -> AssetResult<u16> {
    Ok(u16::from_le_bytes(
        b.get(o..o + 2)
            .ok_or_else(|| AssetError::InvalidFormat("AWC EOF u16".into()))?
            .try_into()
            .unwrap(),
    ))
}
fn rd32(b: &[u8], o: usize) -> AssetResult<u32> {
    Ok(u32::from_le_bytes(
        b.get(o..o + 4)
            .ok_or_else(|| AssetError::InvalidFormat("AWC EOF u32".into()))?
            .try_into()
            .unwrap(),
    ))
}
fn rd64(b: &[u8], o: usize) -> AssetResult<u64> {
    Ok(u64::from_le_bytes(
        b.get(o..o + 8)
            .ok_or_else(|| AssetError::InvalidFormat("AWC EOF u64".into()))?
            .try_into()
            .unwrap(),
    ))
}

impl AwcContainer {
    pub fn parse(data: Vec<u8>) -> AssetResult<Self> {
        if data.len() < 16 || &data[0..4] != b"ADAT" {
            return Err(AssetError::InvalidFormat("missing ADAT magic".into()));
        }
        let flags = rd32(&data, 4)?;
        let n = rd32(&data, 8)? as usize;
        let header_end = rd32(&data, 12)? as usize;
        if header_end > data.len() {
            return Err(AssetError::InvalidFormat(
                "AWC header_end exceeds file size".into(),
            ));
        }

        let mut cur = 16usize;
        if (flags & 0x40_0000) != 0 {
            cur = cur
                .checked_add(4)
                .ok_or_else(|| AssetError::InvalidFormat("AWC header offset overflow".into()))?;
        }
        if (flags & 0x01_0000) != 0 {
            let extra = n
                .checked_mul(2)
                .ok_or_else(|| AssetError::InvalidFormat("AWC stream count overflow".into()))?;
            cur = cur
                .checked_add(extra)
                .ok_or_else(|| AssetError::InvalidFormat("AWC header offset overflow".into()))?;
        }
        if (flags & 0x20_0000) != 0 {
            let extra = n
                .checked_mul(4)
                .and_then(|v| v.checked_add(4))
                .ok_or_else(|| AssetError::InvalidFormat("AWC stream count overflow".into()))?;
            cur = cur
                .checked_add(extra)
                .ok_or_else(|| AssetError::InvalidFormat("AWC header offset overflow".into()))?;
        }
        let stream_table_bytes = n
            .checked_mul(4)
            .ok_or_else(|| AssetError::InvalidFormat("AWC stream table overflow".into()))?;
        if cur > header_end || stream_table_bytes > header_end - cur {
            return Err(AssetError::InvalidFormat(
                "AWC stream table truncated".into(),
            ));
        }

        let mut stream_meta = Vec::with_capacity(n);
        for _ in 0..n {
            let w = rd32(&data, cur)?;
            cur += 4;
            stream_meta.push((w & 0x1FFF_FFFF, (w >> 29) as usize));
        }

        let mut streams = Vec::with_capacity(n);
        for (idx, (id, tag_count)) in stream_meta.into_iter().enumerate() {
            let tag_bytes = tag_count
                .checked_mul(8)
                .ok_or_else(|| AssetError::InvalidFormat("AWC tag count overflow".into()))?;
            if cur > header_end || tag_bytes > header_end - cur {
                return Err(AssetError::InvalidFormat("AWC tag table truncated".into()));
            }
            let mut tags = Vec::with_capacity(tag_count);
            for _ in 0..tag_count {
                let tw = rd64(&data, cur)?;
                cur += 8;
                let tag_type = (tw >> 56) as u8;
                let size = ((tw >> 28) & 0x0FFF_FFFF) as u32;
                let offset = (tw & 0x0FFF_FFFF) as u32;
                tags.push(AwcTag {
                    tag_type,
                    offset,
                    size,
                });
            }

            let mut codec = 0xFFu8;
            let mut sample_rate = 48000u16;
            let mut samples = 0u32;
            let mut loop_start = -1i32;

            if let Some(fmt_tag) = tags.iter().find(|t| t.tag_type == TAG_FORMAT) {
                let fo = fmt_tag.offset as usize;
                if fo + 0x1E <= data.len() {
                    let first_cnt = rd32(&data, fo)?;
                    loop_start = rd32(&data, fo + 4)? as i32;
                    sample_rate = rd16(&data, fo + 8)?;
                    let second_cnt = rd32(&data, fo + 0x0C)?;
                    samples = if second_cnt > 0 {
                        second_cnt
                    } else {
                        first_cnt
                    };
                    codec = data[fo + 0x1C];
                }
            }

            streams.push(AwcStream {
                index: idx,
                id,
                tags,
                codec,
                sample_rate,
                samples,
                loop_start,
            });
        }

        Ok(Self {
            flags,
            streams,
            raw: data,
        })
    }

    pub fn summaries(&self) -> Vec<AwcStreamSummary> {
        self.streams
            .iter()
            .map(|s| {
                let (codec_name, export_ext) = match s.codec {
                    CODEC_PCM16 => ("PCM16", "wav"),
                    CODEC_OPUS => ("Opus", "opus"),
                    CODEC_FOURIER_IR => ("Fourier IR", "wav"),
                    CODEC_XMA2 => ("XMA2", "xma"),
                    _ => ("Unknown", "bin"),
                };
                let rate = s.sample_rate.max(1) as f32;
                let duration_secs = s.samples as f32 / rate;
                let waveform_peaks = self.stream_waveform(s, 200);
                AwcStreamSummary {
                    index: s.index,
                    id: s.id,
                    codec_name: codec_name.into(),
                    codec_id: s.codec,
                    sample_rate: s.sample_rate,
                    samples: s.samples,
                    duration_secs,
                    export_ext: export_ext.into(),
                    waveform_peaks,
                }
            })
            .collect()
    }

    fn tag_bytes(&self, stream: &AwcStream, tag_type: u8) -> Option<&[u8]> {
        let t = stream.tags.iter().find(|t| t.tag_type == tag_type)?;
        let s = t.offset as usize;
        let e = s.checked_add(t.size as usize)?;
        self.raw.get(s..e)
    }

    fn stream_waveform(&self, stream: &AwcStream, bins: usize) -> Vec<f32> {
        if stream.codec == CODEC_PCM16 {
            if let Some(pcm) = self.tag_bytes(stream, TAG_DATA) {
                let samples: Vec<i16> = pcm
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| i16::from_le_bytes([c[0], c[1]]))
                    .collect();
                return compute_waveform(&samples, bins);
            }
        }
        // Use embedded 0x36 peaks tag if present.
        if let Some(peaks) = self.tag_bytes(stream, TAG_PEAKS) {
            let vals: Vec<f32> = peaks
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]) as f32 / 65535.0)
                .collect();
            if !vals.is_empty() {
                return resample_peaks(&vals, bins);
            }
        }
        vec![0.0; bins.min(32)]
    }

    /// Export stream `index` to its native lossless container (`wav`, `opus`, or `xma`).
    pub fn export_stream(&self, index: usize) -> AssetResult<(Vec<u8>, &'static str)> {
        let stream = self
            .streams
            .get(index)
            .ok_or_else(|| AssetError::InvalidFormat("AWC stream index out of range".into()))?;
        let data = self
            .tag_bytes(stream, TAG_DATA)
            .ok_or_else(|| AssetError::InvalidFormat("AWC stream has no data tag".into()))?;

        match stream.codec {
            CODEC_PCM16 => {
                let spec = WavSpec {
                    channels: 1,
                    sample_rate: stream.sample_rate as u32,
                    bits_per_sample: 16,
                    sample_format: SampleFormat::Int,
                };
                let mut cur = Cursor::new(Vec::new());
                {
                    let mut wr = WavWriter::new(&mut cur, spec)
                        .map_err(|e| AssetError::Codec(e.to_string()))?;
                    for c in data.as_chunks::<2>().0 {
                        wr.write_sample(i16::from_le_bytes([c[0], c[1]]))
                            .map_err(|e| AssetError::Codec(e.to_string()))?;
                    }
                    wr.finalize()
                        .map_err(|e| AssetError::Codec(e.to_string()))?;
                }
                Ok((cur.into_inner(), "wav"))
            }
            CODEC_OPUS => {
                let packets = extract_opus_packets(data);
                let ogg_bytes = mux_ogg_opus(
                    stream.id,
                    stream.sample_rate as u32,
                    OPUS_PRE_SKIP,
                    &packets,
                )?;
                Ok((ogg_bytes, "opus"))
            }
            CODEC_XMA2 => {
                // Wrap raw XMA2 packets into a standard RIFF XMA (format 0x0166) container.
                let mut out = Vec::with_capacity(44 + data.len());
                out.extend_from_slice(b"RIFF");
                out.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
                out.extend_from_slice(b"WAVE");
                out.extend_from_slice(b"fmt ");
                out.extend_from_slice(&16u32.to_le_bytes());
                out.extend_from_slice(&0x0166u16.to_le_bytes()); // XMA2
                out.extend_from_slice(&1u16.to_le_bytes());
                out.extend_from_slice(&(stream.sample_rate as u32).to_le_bytes());
                out.extend_from_slice(&(stream.sample_rate as u32 * 2).to_le_bytes());
                out.extend_from_slice(&2u16.to_le_bytes());
                out.extend_from_slice(&16u16.to_le_bytes());
                out.extend_from_slice(b"data");
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(data);
                Ok((out, "xma"))
            }
            CODEC_FOURIER_IR => {
                // Read-only fallback marker until verified inverse FFT matches retail tolerance.
                Err(AssetError::Unverified(
                    "Fourier IR (codec 0x02) WAV export requires overlap-add IFFT verification on real samples".into(),
                ))
            }
            other => Err(AssetError::Unverified(format!(
                "unsupported AWC codec 0x{other:02X}"
            ))),
        }
    }

    /// Replace stream `index` with a 16-bit mono WAV (for PCM16 streams) or encode WAV -> 2 KiB Opus pages
    /// (for Opus streams), rebuilding the container cleanly.
    pub fn replace_stream_with_wav(&self, index: usize, wav_bytes: &[u8]) -> AssetResult<Vec<u8>> {
        let mut reader = WavReader::new(Cursor::new(wav_bytes))
            .map_err(|e| AssetError::Codec(format!("invalid WAV: {e}")))?;
        let spec = reader.spec();
        if spec.channels != 1 {
            return Err(AssetError::WriteRefused(
                "AWC stream replacement expects mono WAV".into(),
            ));
        }
        let samples: Vec<i16> = reader
            .samples::<i16>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| AssetError::Codec(format!("WAV sample read error: {e}")))?;

        let target = self
            .streams
            .get(index)
            .ok_or_else(|| AssetError::InvalidFormat("stream index out of range".into()))?;

        match target.codec {
            CODEC_PCM16 => {
                let mut pcm = Vec::with_capacity(samples.len() * 2);
                for s in &samples {
                    pcm.extend_from_slice(&s.to_le_bytes());
                }
                build_single_or_multi_awc(
                    &self.streams,
                    &self.raw,
                    index,
                    pcm,
                    spec.sample_rate as u16,
                    samples.len() as u32,
                    CODEC_PCM16,
                )
            }
            CODEC_OPUS => {
                // Encode 48 kHz mono PCM to 20 ms (960-sample) Opus frames packed in 2 KiB pages.
                let mut encoder =
                    opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Audio)
                        .map_err(|e| AssetError::Codec(format!("Opus init error: {e}")))?;
                let frame_size = 960usize;
                let mut pages = Vec::new();
                let mut page = Vec::with_capacity(OPUS_PAGE_SIZE);
                let mut pkt_buf = vec![0u8; 1024];

                let mut pos = 0usize;
                while pos < samples.len() {
                    let mut frame = vec![0i16; frame_size];
                    let take = (samples.len() - pos).min(frame_size);
                    frame[..take].copy_from_slice(&samples[pos..pos + take]);
                    pos += take;

                    let n = encoder
                        .encode(&frame, &mut pkt_buf)
                        .map_err(|e| AssetError::Codec(format!("Opus encode error: {e}")))?;
                    if page.len() + 2 + n + 2 > OPUS_PAGE_SIZE {
                        page.resize(OPUS_PAGE_SIZE, 0);
                        pages.extend_from_slice(&page);
                        page.clear();
                    }
                    page.extend_from_slice(&(n as u16).to_le_bytes());
                    page.extend_from_slice(&pkt_buf[..n]);
                }
                if !page.is_empty() {
                    page.resize(OPUS_PAGE_SIZE, 0);
                    pages.extend_from_slice(&page);
                }
                build_single_or_multi_awc(
                    &self.streams,
                    &self.raw,
                    index,
                    pages,
                    48000,
                    samples.len() as u32,
                    CODEC_OPUS,
                )
            }
            other => Err(AssetError::WriteRefused(format!(
                "replacing AWC codec 0x{other:02X} is not supported"
            ))),
        }
    }

    /// Build a minimal valid synthetic `ADAT` `.awc` container with a single PCM16 or Opus stream.
    pub fn build_synthetic_pcm(stream_id: u32, sample_rate: u16, samples: &[i16]) -> Vec<u8> {
        let mut pcm = Vec::with_capacity(samples.len() * 2);
        for s in samples {
            pcm.extend_from_slice(&s.to_le_bytes());
        }
        let mut fmt = [0u8; 32];
        fmt[0..4].copy_from_slice(&(samples.len() as u32).to_le_bytes());
        fmt[4..8].copy_from_slice(&u32::MAX.to_le_bytes()); // no loop
        fmt[8..10].copy_from_slice(&sample_rate.to_le_bytes());
        fmt[12..16].copy_from_slice(&(samples.len() as u32).to_le_bytes());
        fmt[0x16..0x18].copy_from_slice(&0xFFFFu16.to_le_bytes());
        fmt[0x1C] = CODEC_PCM16;
        fmt[0x1D] = 1;

        let header_end: usize = 16 + 4 + 2 * 8; // 16 hdr + 1 stream word + 2 tags
        let data_off = header_end.next_multiple_of(16);
        let fmt_off = (data_off + pcm.len()).next_multiple_of(16);
        let total = fmt_off + fmt.len();

        let mut out = vec![0u8; total];
        out[0..4].copy_from_slice(b"ADAT");
        out[4..8].copy_from_slice(&0xFF00_0001u32.to_le_bytes());
        out[8..12].copy_from_slice(&1u32.to_le_bytes());
        out[12..16].copy_from_slice(&(header_end as u32).to_le_bytes());

        let stream_word = (stream_id & 0x1FFF_FFFF) | (2u32 << 29);
        out[16..20].copy_from_slice(&stream_word.to_le_bytes());

        let tag_data = ((TAG_DATA as u64) << 56) | ((pcm.len() as u64) << 28) | (data_off as u64);
        let tag_fmt = ((TAG_FORMAT as u64) << 56) | ((fmt.len() as u64) << 28) | (fmt_off as u64);
        out[20..28].copy_from_slice(&tag_data.to_le_bytes());
        out[28..36].copy_from_slice(&tag_fmt.to_le_bytes());

        out[data_off..data_off + pcm.len()].copy_from_slice(&pcm);
        out[fmt_off..fmt_off + fmt.len()].copy_from_slice(&fmt);
        out
    }

    pub fn build_synthetic_opus(stream_id: u32, wav_samples_48k: &[i16]) -> AssetResult<Vec<u8>> {
        let mut encoder = opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Audio)
            .map_err(|e| AssetError::Codec(format!("Opus init error: {e}")))?;
        let frame_size = 960usize;
        let mut pages = Vec::new();
        let mut page = Vec::with_capacity(OPUS_PAGE_SIZE);
        let mut pkt_buf = vec![0u8; 1024];
        let mut pos = 0usize;
        while pos < wav_samples_48k.len() {
            let mut frame = vec![0i16; frame_size];
            let take = (wav_samples_48k.len() - pos).min(frame_size);
            frame[..take].copy_from_slice(&wav_samples_48k[pos..pos + take]);
            pos += take;
            let n = encoder
                .encode(&frame, &mut pkt_buf)
                .map_err(|e| AssetError::Codec(format!("Opus encode error: {e}")))?;
            if page.len() + 2 + n + 2 > OPUS_PAGE_SIZE {
                page.resize(OPUS_PAGE_SIZE, 0);
                pages.extend_from_slice(&page);
                page.clear();
            }
            page.extend_from_slice(&(n as u16).to_le_bytes());
            page.extend_from_slice(&pkt_buf[..n]);
        }
        if !page.is_empty() {
            page.resize(OPUS_PAGE_SIZE, 0);
            pages.extend_from_slice(&page);
        }

        let mut fmt = [0u8; 32];
        fmt[0..4].copy_from_slice(&(wav_samples_48k.len() as u32).to_le_bytes());
        fmt[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        fmt[8..10].copy_from_slice(&48000u16.to_le_bytes());
        fmt[12..16].copy_from_slice(&(wav_samples_48k.len() as u32).to_le_bytes());
        fmt[0x1C] = CODEC_OPUS;
        fmt[0x1D] = 1;

        let header_end: usize = 16 + 4 + 2 * 8;
        let data_off = header_end.next_multiple_of(16);
        let fmt_off = (data_off + pages.len()).next_multiple_of(16);
        let total = fmt_off + fmt.len();

        let mut out = vec![0u8; total];
        out[0..4].copy_from_slice(b"ADAT");
        out[4..8].copy_from_slice(&0xFF00_0001u32.to_le_bytes());
        out[8..12].copy_from_slice(&1u32.to_le_bytes());
        out[12..16].copy_from_slice(&(header_end as u32).to_le_bytes());
        out[16..20].copy_from_slice(&((stream_id & 0x1FFF_FFFF) | (2u32 << 29)).to_le_bytes());

        let tag_data = ((TAG_DATA as u64) << 56) | ((pages.len() as u64) << 28) | (data_off as u64);
        let tag_fmt = ((TAG_FORMAT as u64) << 56) | ((fmt.len() as u64) << 28) | (fmt_off as u64);
        out[20..28].copy_from_slice(&tag_data.to_le_bytes());
        out[28..36].copy_from_slice(&tag_fmt.to_le_bytes());

        out[data_off..data_off + pages.len()].copy_from_slice(&pages);
        out[fmt_off..fmt_off + fmt.len()].copy_from_slice(&fmt);
        Ok(out)
    }

    /// Build a valid multi-stream synthetic `ADAT` `.awc` bank mixing PCM16 and Opus streams.
    pub fn build_synthetic_bank(streams: &[(u32, u8, u16, &[i16])]) -> AssetResult<Vec<u8>> {
        if streams.is_empty() {
            return Err(AssetError::InvalidFormat(
                "AWC bank requires at least one stream".into(),
            ));
        }
        let header_end = 16 + streams.len() * 4 + streams.len() * 2 * 8;
        let mut out = vec![0u8; header_end.next_multiple_of(16)];
        let mut stream_words = Vec::with_capacity(streams.len());
        let mut tag_words = Vec::with_capacity(streams.len() * 2);

        for &(stream_id, codec, sample_rate, samples) in streams {
            let (data_payload, effective_rate) = match codec {
                CODEC_PCM16 => {
                    let mut pcm = Vec::with_capacity(samples.len() * 2);
                    for s in samples {
                        pcm.extend_from_slice(&s.to_le_bytes());
                    }
                    (pcm, sample_rate)
                }
                CODEC_OPUS => {
                    let mut encoder =
                        opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Audio)
                            .map_err(|e| AssetError::Codec(format!("Opus init error: {e}")))?;
                    let frame_size = 960usize;
                    let mut pages = Vec::new();
                    let mut page = Vec::with_capacity(OPUS_PAGE_SIZE);
                    let mut pkt_buf = vec![0u8; 1024];
                    let mut pos = 0usize;
                    while pos < samples.len() {
                        let mut frame = vec![0i16; frame_size];
                        let take = (samples.len() - pos).min(frame_size);
                        frame[..take].copy_from_slice(&samples[pos..pos + take]);
                        pos += take;
                        let n = encoder
                            .encode(&frame, &mut pkt_buf)
                            .map_err(|e| AssetError::Codec(format!("Opus encode error: {e}")))?;
                        if page.len() + 2 + n + 2 > OPUS_PAGE_SIZE {
                            page.resize(OPUS_PAGE_SIZE, 0);
                            pages.extend_from_slice(&page);
                            page.clear();
                        }
                        page.extend_from_slice(&(n as u16).to_le_bytes());
                        page.extend_from_slice(&pkt_buf[..n]);
                    }
                    if !page.is_empty() {
                        page.resize(OPUS_PAGE_SIZE, 0);
                        pages.extend_from_slice(&page);
                    }
                    (pages, 48000)
                }
                other => {
                    return Err(AssetError::Unverified(format!(
                        "unsupported synthetic AWC codec 0x{other:02X}"
                    )));
                }
            };

            let mut fmt = [0u8; 32];
            fmt[0..4].copy_from_slice(&(samples.len() as u32).to_le_bytes());
            fmt[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
            fmt[8..10].copy_from_slice(&effective_rate.to_le_bytes());
            fmt[12..16].copy_from_slice(&(samples.len() as u32).to_le_bytes());
            fmt[0x16..0x18].copy_from_slice(&0xFFFFu16.to_le_bytes());
            fmt[0x1C] = codec;
            fmt[0x1D] = 1;

            let data_off = out.len().next_multiple_of(16);
            out.resize(data_off, 0);
            out.extend_from_slice(&data_payload);

            let fmt_off = out.len().next_multiple_of(16);
            out.resize(fmt_off, 0);
            out.extend_from_slice(&fmt);

            stream_words.push((stream_id & 0x1FFF_FFFF) | (2u32 << 29));
            tag_words.push(
                ((TAG_DATA as u64) << 56) | ((data_payload.len() as u64) << 28) | (data_off as u64),
            );
            tag_words
                .push(((TAG_FORMAT as u64) << 56) | ((fmt.len() as u64) << 28) | (fmt_off as u64));
        }

        out[0..4].copy_from_slice(b"ADAT");
        out[4..8].copy_from_slice(&0xFF00_0001u32.to_le_bytes());
        out[8..12].copy_from_slice(&(streams.len() as u32).to_le_bytes());
        out[12..16].copy_from_slice(&(header_end as u32).to_le_bytes());
        let mut cur = 16usize;
        for w in stream_words {
            out[cur..cur + 4].copy_from_slice(&w.to_le_bytes());
            cur += 4;
        }
        for tw in tag_words {
            out[cur..cur + 8].copy_from_slice(&tw.to_le_bytes());
            cur += 8;
        }
        Ok(out)
    }
}

fn build_single_or_multi_awc(
    streams: &[AwcStream],
    old_raw: &[u8],
    replace_idx: usize,
    new_data: Vec<u8>,
    new_rate: u16,
    new_samples: u32,
    new_codec: u8,
) -> AssetResult<Vec<u8>> {
    let total_tags: usize = streams.iter().map(|s| s.tags.len()).sum();
    let header_end = 16 + streams.len() * 4 + total_tags * 8;
    let mut out = vec![0u8; header_end.next_multiple_of(16)];
    let mut tags_out = Vec::with_capacity(total_tags);

    for s in streams {
        for t in &s.tags {
            let payload = if s.index == replace_idx && t.tag_type == TAG_DATA {
                new_data.clone()
            } else if s.index == replace_idx && t.tag_type == TAG_FORMAT {
                let mut f = vec![0u8; 32];
                f[0..4].copy_from_slice(&new_samples.to_le_bytes());
                f[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
                f[8..10].copy_from_slice(&new_rate.to_le_bytes());
                f[12..16].copy_from_slice(&new_samples.to_le_bytes());
                f[0x1C] = new_codec;
                f[0x1D] = 1;
                f
            } else {
                let start = t.offset as usize;
                let end = start
                    .checked_add(t.size as usize)
                    .ok_or_else(|| AssetError::InvalidFormat("AWC tag slice overflow".into()))?;
                let slice = old_raw.get(start..end).ok_or_else(|| {
                    AssetError::InvalidFormat("AWC tag payload out of bounds".into())
                })?;
                slice.to_vec()
            };
            let align = if t.tag_type == TAG_DATA { 16 } else { 4 };
            let pad_to = out.len().next_multiple_of(align);
            out.resize(pad_to, 0);
            let off = out.len();
            let sz = payload.len();
            if off >= (1 << 28) || sz >= (1 << 28) {
                return Err(AssetError::InvalidFormat(
                    "AWC tag offset or size exceeds 28-bit limit (256 MiB)".into(),
                ));
            }
            out.extend_from_slice(&payload);
            tags_out.push(((t.tag_type as u64) << 56) | ((sz as u64) << 28) | (off as u64));
        }
    }

    out[0..4].copy_from_slice(b"ADAT");
    out[4..8].copy_from_slice(&0xFF00_0001u32.to_le_bytes());
    out[8..12].copy_from_slice(&(streams.len() as u32).to_le_bytes());
    out[12..16].copy_from_slice(&(header_end as u32).to_le_bytes());
    let mut cur = 16usize;
    for s in streams {
        let w = (s.id & 0x1FFF_FFFF) | ((s.tags.len() as u32) << 29);
        out[cur..cur + 4].copy_from_slice(&w.to_le_bytes());
        cur += 4;
    }
    for tw in tags_out {
        out[cur..cur + 8].copy_from_slice(&tw.to_le_bytes());
        cur += 8;
    }
    Ok(out)
}

fn extract_opus_packets(data: &[u8]) -> Vec<Vec<u8>> {
    let mut packets = Vec::new();
    for page in data.chunks(OPUS_PAGE_SIZE) {
        let mut p = 0usize;
        while p + 2 <= page.len() {
            let len = u16::from_le_bytes([page[p], page[p + 1]]) as usize;
            p += 2;
            if len == 0 || p + len > page.len() {
                break;
            }
            packets.push(page[p..p + len].to_vec());
            p += len;
        }
    }
    packets
}

fn mux_ogg_opus(
    serial: u32,
    input_rate: u32,
    pre_skip: u16,
    packets: &[Vec<u8>],
) -> AssetResult<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    {
        let mut writer = PacketWriter::new(&mut out);
        // OpusHead (RFC 7845)
        let mut head = Vec::with_capacity(19);
        head.extend_from_slice(b"OpusHead");
        head.push(1); // version
        head.push(1); // channels (mono)
        head.extend_from_slice(&pre_skip.to_le_bytes());
        head.extend_from_slice(&input_rate.to_le_bytes());
        head.extend_from_slice(&0i16.to_le_bytes()); // output gain
        head.push(0); // mapping family 0
        writer
            .write_packet(head, serial, PacketWriteEndInfo::EndPage, 0)
            .map_err(|e| AssetError::Codec(e.to_string()))?;

        // OpusTags
        let mut tags = Vec::new();
        tags.extend_from_slice(b"OpusTags");
        let vendor = b"ViceVI";
        tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        tags.extend_from_slice(vendor);
        tags.extend_from_slice(&0u32.to_le_bytes());
        writer
            .write_packet(tags, serial, PacketWriteEndInfo::EndPage, 0)
            .map_err(|e| AssetError::Codec(e.to_string()))?;

        let mut granule = 0u64;
        for (i, pkt) in packets.iter().enumerate() {
            granule += 960; // 20 ms at 48 kHz
            let end_info = if i + 1 == packets.len() {
                PacketWriteEndInfo::EndStream
            } else {
                PacketWriteEndInfo::NormalPacket
            };
            writer
                .write_packet(pkt.clone(), serial, end_info, granule)
                .map_err(|e| AssetError::Codec(e.to_string()))?;
        }
    }
    Ok(out.into_inner())
}

pub fn compute_waveform(samples: &[i16], bins: usize) -> Vec<f32> {
    if samples.is_empty() || bins == 0 {
        return Vec::new();
    }
    let chunk = (samples.len() / bins).max(1);
    samples
        .chunks(chunk)
        .take(bins)
        .map(|c| {
            let max_abs = c.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
            max_abs as f32 / 32768.0
        })
        .collect()
}

fn resample_peaks(peaks: &[f32], bins: usize) -> Vec<f32> {
    if peaks.len() <= bins {
        return peaks.to_vec();
    }
    let step = peaks.len() as f32 / bins as f32;
    (0..bins)
        .map(|i| {
            let s = (i as f32 * step) as usize;
            let e = (((i + 1) as f32 * step) as usize)
                .max(s + 1)
                .min(peaks.len());
            peaks[s..e].iter().copied().fold(0.0f32, f32::max)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_stream_count_rejected_before_alloc() {
        let mut buf = vec![0u8; 16];
        buf[0..4].copy_from_slice(b"ADAT");
        buf[4..8].copy_from_slice(&0u32.to_le_bytes());
        buf[8..12].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        buf[12..16].copy_from_slice(&16u32.to_le_bytes());
        assert!(AwcContainer::parse(buf).is_err());
    }
}
