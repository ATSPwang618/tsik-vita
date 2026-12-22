//! Native-rate stereo DSP-ADPCM. Index on the existing decode worker, then
//! decode four 14-sample packets at a time. No disk access, allocation, lock or
//! unbounded seek in the mixer, even on a loop starting inside a packet.
use crate::codec::decode_dsp_into;
use anyhow::{Context, Result, ensure};

const FRAMES: usize = 56;
const BYTES: usize = FRAMES / 14 * 8;
type History = (i16, i16);
type Channel = (usize, [i16; 16], History);

#[derive(Debug)]
pub struct IndexedWave {
    pub(crate) samples: usize,
    pub(super) data: Vec<u8>,
    channels: [Channel; 2],
    index: Vec<[History; 2]>,
}

pub(crate) struct WaveBlock {
    number: usize,
    frames: [[f32; 2]; FRAMES],
}

impl Default for WaveBlock {
    fn default() -> Self {
        Self { number: usize::MAX, frames: [[0.; 2]; FRAMES] }
    }
}

impl IndexedWave {
    pub(super) fn build(data: Vec<u8>, samples: usize, channels: [Channel; 2]) -> Result<Self> {
        ensure!((1..=4_000_000).contains(&samples), "invalid DSP sample count");
        let len = samples.div_ceil(14) * 8;
        for (start, _, _) in &channels {
            ensure!(start.checked_add(len).is_some_and(|end| end <= data.len()), "truncated FWAV DSP channel");
        }
        ensure!(channels[0].0.abs_diff(channels[1].0) >= len, "overlapping FWAV DSP channels");
        let count = samples.div_ceil(FRAMES);
        let mut index = Vec::new();
        index.try_reserve_exact(count).context("FWAV seek index allocation")?;
        let mut history = channels.map(|c| c.2);
        for block in 0..count {
            index.push(history);
            if block + 1 == count { break; }
            for (ch, (start, coefs, _)) in channels.iter().enumerate() {
                let at = start + block * BYTES;
                history[ch] = decode_dsp_into(&data[at..at+BYTES], FRAMES, coefs, history[ch], |_, _| {});
            }
        }
        let wave = Self { data, samples, channels, index };
        ensure!(wave.bytes() <= knife_perf::memory_budget::CPU_SOUND_PREPARED_BYTES,
            "indexed FWAV exceeds sound budget");
        Ok(wave)
    }

    pub(crate) fn bytes(&self) -> usize {
        self.data.capacity() + self.index.capacity() * size_of::<[History; 2]>() + size_of::<Self>()
    }

    pub(crate) fn read(&self, i: usize, block: &mut WaveBlock) -> [f32; 2] {
        let n = i / FRAMES;
        if block.number != n {
            let count = (self.samples - n * FRAMES).min(FRAMES);
            for (ch, (start, coefs, _)) in self.channels.iter().enumerate() {
                let at = start + n * BYTES;
                decode_dsp_into(&self.data[at..], count, coefs, self.index[n][ch],
                    |j, sample| block.frames[j][ch] = sample);
            }
            block.number = n;
        }
        block.frames[i % FRAMES]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn index_rejects_missing_or_overlapping_packets_before_playback() {
        let channels = [0, 32].map(|at| (at, [0; 16], (0,0)));
        assert!(IndexedWave::build(vec![0;63], 56, channels).is_err());
        assert!(IndexedWave::build(vec![0;80], 57, channels).is_err());
        assert!(IndexedWave::build(vec![0;64], usize::MAX, channels).is_err());
        assert!(IndexedWave::build(vec![0;64], 56, channels).is_ok());
    }
}

#[cfg(test)]
#[test]
fn mixer_matches_uncompressed_pcm_across_loop_seek_pause_and_one_shot_end() {
    use crate::{Control, Curve, Pcm, PcmSound, Ramp};
    use std::sync::{Arc, atomic::AtomicBool};
    let samples: usize = 183;
    let bytes = samples.div_ceil(14usize) * 8;
    let data: Vec<u8> = (0..bytes*2).map(|i| if i%8 == 0 { 5 } else { (37*i) as u8 }).collect();
    let mut coefs = [0;16];
    coefs[..2].copy_from_slice(&[1536,-256]);
    let channels = [0,bytes].map(|offset| (offset,coefs,(32,-64)));
    let mut frames = vec![[0.;2];samples];
    for (ch,(offset,coefs,history)) in channels.iter().enumerate() {
        decode_dsp_into(&data[*offset..],samples,coefs,*history,|i,x| frames[i][ch]=x);
    }
    let wave = Arc::new(IndexedWave::build(data,samples,channels).unwrap());
    let voice = |stream, looping| PcmSound {
        pcm: Arc::new(Pcm { sample_rate: 48_000, mono:false, loop_range:Some((37,samples)),
            frames: if stream { Vec::new() } else { frames.clone() },
            wave: if stream { Some(wave.clone()) } else { None } }),
        partial:false, base:0, pos:159., looping,
        ctl:Arc::new(parking_lot::Mutex::new(Control {
            volume:Ramp { from:1., to:1., len:0., t:0. }, gain:0.75, curve:Curve::Linear,
            pan:0.1, stop_after_ramp:false, stop_now:false, paused:false, swap:None,
        })), finished:Arc::new(AtomicBool::new(false)), done:false, kernel:None,
    };
    for looping in [false,true] {
        let mut a=voice(true,looping);
        let mut b=voice(false,looping);
        for (i,len) in [13,56,137,960].into_iter().enumerate() {
            let mut out=Vec::new();
            a.ctl.lock().paused=i==1;
            b.ctl.lock().paused=i==1;
            a.process_frames(len,1./48_000.,|_,x|out.push(x));
            b.process_frames(len,1./48_000.,|j,x|assert_eq!(out[j],x));
            assert_eq!((a.done,a.pos),(b.done,b.pos));
        }
        assert_eq!(a.done,!looping);
    }
}
