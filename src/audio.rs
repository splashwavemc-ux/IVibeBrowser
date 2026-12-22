use anyhow::Result;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Source, buffer::SamplesBuffer};
use std::{io::Cursor, time::Duration};
pub struct Audio {
    _stream: OutputStream,
    out: OutputStreamHandle,
    source: SamplesBuffer<f32>,
    vol: f32,
}
impl Audio {
    pub fn load(bytes: Vec<u8>) -> Result<Self> {
        let d = Decoder::new(Cursor::new(bytes))?;
        let source = SamplesBuffer::new(
            d.channels(),
            d.sample_rate(),
            d.take_duration(Duration::from_secs(2))
                .convert_samples::<f32>()
                .collect::<Vec<_>>(),
        );
        let (_stream, out) = OutputStream::try_default()?;
        Ok(Self {
            _stream,
            out,
            source,
            vol: 1.0,
        })
    }
    /// Громкость 0.0..1.0 (Typing SFX — ползунок пользователя;
    /// звук наведения остаётся на полной громкости).
    pub fn set_volume(&mut self, v: f32) {
        self.vol = v.clamp(0.0, 1.0);
    }
    pub fn play(&self) {
        let _ = self.out.play_raw(self.source.clone().amplify(self.vol));
    }
}
