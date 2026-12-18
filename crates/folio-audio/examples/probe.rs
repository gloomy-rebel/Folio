//! Shows how Folio decodes audio files: `cargo run -p folio-audio --example probe -- FILE…`

use std::path::Path;
use std::time::{Duration, Instant};

use folio_audio::Decoder;

fn probe(path: &Path) -> Result<(), folio_audio::Error> {
    let begin = Instant::now();
    let mut decoder = Decoder::open(path)?;
    println!(
        "  opened in {:?}, says {:?}",
        begin.elapsed(),
        decoder.duration()
    );
    let (mut sound, mut frames, mut energy) = (Vec::new(), 0_usize, 0.0_f64);
    let begin = Instant::now();
    while decoder.next(&mut sound)?.is_some() {
        frames += sound.len();
        energy += sound.iter().map(|f| f64::from(f[0] * f[0])).sum::<f64>();
        sound.clear();
    }
    let seconds = frames as f64 / f64::from(decoder.rate());
    println!(
        "  {seconds:.3} s at {} Hz, level {:.4}, decoded in {:?}",
        decoder.rate(),
        (energy / frames.max(1) as f64).sqrt(),
        begin.elapsed()
    );
    for part in [0.9, 0.1, 0.5] {
        let to = Duration::from_secs_f64(seconds * part);
        let begin = Instant::now();
        decoder.seek(to)?;
        let at = decoder.next(&mut sound)?;
        println!("  sought {to:?}, got {at:?} in {:?}", begin.elapsed());
        sound.clear();
    }
    Ok(())
}

fn main() {
    for path in std::env::args_os().skip(1) {
        println!("{}", path.to_string_lossy());
        if let Err(error) = probe(Path::new(&path)) {
            println!("  {error}");
        }
    }
}
