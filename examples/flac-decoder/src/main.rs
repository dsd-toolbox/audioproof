//! `flac-decoder INPUT OUTPUT`: decodes a FLAC file with `rusty_flac` into a WAV file of the same sample size.
//! Status 1 when the decoder refuses the file. A panic is turned into an abort, so that `audio-verify` counts it as a crash.

use std::error::Error;

fn main() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        report(p);
        std::process::abort();
    }));
    if let Err(e) = decode() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn decode() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        return Err("usage: flac-decoder INPUT OUTPUT".into());
    };
    let (info, pcm) = rusty_flac::decode_verified(&std::fs::read(input)?)?;
    let bytes = info.bits_per_sample.div_ceil(8);
    // WAV holds whole bytes: a 12 or 20-bit sample sits at the top of them, and 8-bit samples have an offset
    let up = bytes * 8 - info.bits_per_sample;
    let offset = if bytes == 1 { 128 } else { 0 };
    let frames = pcm.first().map_or(0, Vec::len);
    let size = u32::try_from(frames as u64 * u64::from(info.channels * bytes))?;
    let riff = size.checked_add(36).ok_or("too long for a WAV file")?;

    let mut wav = b"RIFF".to_vec();
    wav.extend(riff.to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0");
    wav.extend((info.channels as u16).to_le_bytes());
    wav.extend(info.sample_rate.to_le_bytes());
    wav.extend((info.sample_rate * info.channels * bytes).to_le_bytes());
    wav.extend(((info.channels * bytes) as u16).to_le_bytes());
    wav.extend(((bytes * 8) as u16).to_le_bytes());
    wav.extend(b"data");
    wav.extend(size.to_le_bytes());
    for i in 0..frames {
        for channel in &pcm {
            let v = (channel[i] << up) + offset;
            wav.extend(&v.to_le_bytes()[..bytes as usize]);
        }
    }
    std::fs::write(output, wav)?;
    Ok(())
}
