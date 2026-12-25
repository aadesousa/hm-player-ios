//! El sonido de una cinta VHS, para el shader del mismo nombre.
//!
//! Va sobre la mezcla final, así que lo oye todo: efectos, música y MIDI (que se sintetiza antes de
//! llegar al mezclador). Lo que lo hace sonar a cinta, y no solo a «sonido malo»:
//!
//! - **Vaivén de velocidad** (wow y flutter): el cabezal no lee la cinta a velocidad constante, así
//!   que el tono sube y baja un poco, despacio (wow) y deprisa (flutter). Se hace con una línea de
//!   retardo cuyo retardo oscila.
//! - **Banda estrecha**: la cinta lineal pierde agudos y graves. Dos filtros de paso bajo seguidos y
//!   uno de paso alto lo recortan.
//! - **Saturación suave**: la cinta comprime los picos.
//! - **Siseo** de fondo.
//! - **Caídas** de nivel (dropouts): de vez en cuando la señal se hunde unos milisegundos.

use std::f32::consts::PI;

/// Muestras de la línea de retardo por canal: más que el retardo máximo con holgura.
const DELAY_LEN: usize = 4096;
/// Retardo base en muestras a 48 kHz; el vaivén lo mueve alrededor de este valor.
const BASE_DELAY: f32 = 64.0;

pub struct VhsTape {
    delay: Vec<Vec<f32>>,
    position: usize,
    wow: f32,
    flutter: f32,
    flutter_fast: f32,
    low_a: Vec<f32>,
    low_b: Vec<f32>,
    high: Vec<f32>,
    rng: u32,
    drop_left: u32,
    drop_total: u32,
    drop_depth: f32,
}

impl Default for VhsTape {
    fn default() -> Self {
        Self::new()
    }
}

impl VhsTape {
    pub fn new() -> Self {
        Self {
            delay: Vec::new(),
            position: 0,
            wow: 0.0,
            flutter: 0.0,
            flutter_fast: 0.0,
            low_a: Vec::new(),
            low_b: Vec::new(),
            high: Vec::new(),
            rng: 0x9e37_79b9,
            drop_left: 0,
            drop_total: 1,
            drop_depth: 0.0,
        }
    }

    /// Número pseudoaleatorio en [0, 1).
    fn random(&mut self) -> f32 {
        // xorshift32: barato y sin reservas, que aquí se llama por muestra.
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Pasa `buffer` (muestras entrelazadas de `channels` canales) por la cinta. `strength` va de
    /// 0 (nada) a 1 (cinta muy gastada).
    pub fn process(&mut self, buffer: &mut [f32], channels: usize, sample_rate: f32, strength: f32) {
        let s = strength.clamp(0.0, 1.0);
        if s <= 0.0 || channels == 0 {
            return;
        }
        if self.delay.len() != channels {
            self.delay = vec![vec![0.0; DELAY_LEN]; channels];
            self.low_a = vec![0.0; channels];
            self.low_b = vec![0.0; channels];
            self.high = vec![0.0; channels];
        }
        // Todo se escala con la frecuencia de muestreo para que suene igual a 44,1 que a 48 kHz.
        let scale = sample_rate / 48_000.0;
        let wow_depth = 35.0 * scale * s;
        let flutter_depth = 1.3 * scale * s;
        let fast_depth = 0.5 * scale * s;
        let base = BASE_DELAY * scale;
        let wow_step = 2.0 * PI * 0.55 / sample_rate;
        let flutter_step = 2.0 * PI * 7.3 / sample_rate;
        let fast_step = 2.0 * PI * 11.9 / sample_rate;
        // Constantes de los filtros: una polo a unos 5 kHz (dos seguidos) y un paso alto a unos 90 Hz.
        let low_k = 1.0 - (-2.0 * PI * 5_000.0 / sample_rate).exp();
        let high_k = 1.0 - (-2.0 * PI * 90.0 / sample_rate).exp();
        let hiss_level = 0.010 * s;
        // Una caída cada par de segundos, de unos 10 a 40 ms.
        let drop_chance = 0.5 * s / sample_rate;

        for frame in buffer.chunks_mut(channels) {
            self.wow = (self.wow + wow_step) % (2.0 * PI);
            self.flutter = (self.flutter + flutter_step) % (2.0 * PI);
            self.flutter_fast = (self.flutter_fast + fast_step) % (2.0 * PI);
            let delay = base
                + wow_depth * self.wow.sin()
                + flutter_depth * self.flutter.sin()
                + fast_depth * (self.flutter_fast * 1.0 + 1.3).sin();
            let read = self.position as f32 + DELAY_LEN as f32 - delay;
            let index = read.floor();
            let fraction = read - index;
            let i0 = index as usize % DELAY_LEN;
            let i1 = (i0 + 1) % DELAY_LEN;

            // Caída de nivel con forma suave.
            if self.drop_left == 0 && self.random() < drop_chance {
                self.drop_total = (sample_rate * (0.010 + 0.030 * self.random())) as u32 + 1;
                self.drop_left = self.drop_total;
                self.drop_depth = 0.35 + 0.45 * self.random();
            }
            let gain = if self.drop_left > 0 {
                let t = 1.0 - self.drop_left as f32 / self.drop_total as f32;
                self.drop_left -= 1;
                1.0 - self.drop_depth * (PI * t).sin()
            } else {
                1.0
            };

            for (channel, sample) in frame.iter_mut().enumerate() {
                let line = &mut self.delay[channel];
                line[self.position] = *sample;
                let delayed = line[i0] * (1.0 - fraction) + line[i1] * fraction;

                // Banda estrecha: dos polos de paso bajo y un paso alto.
                self.low_a[channel] += (delayed - self.low_a[channel]) * low_k;
                self.low_b[channel] += (self.low_a[channel] - self.low_b[channel]) * low_k;
                self.high[channel] += (self.low_b[channel] - self.high[channel]) * high_k;
                let band = self.low_b[channel] - self.high[channel];

                // La cinta comprime los picos.
                let saturated = (band * 1.2).tanh() / 1.2;
                let hiss = (self.random() - 0.5) * hiss_level;
                *sample = (saturated * gain + hiss).clamp(-1.0, 1.0);
            }
            self.position = (self.position + 1) % DELAY_LEN;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn tone(frequency: f32, seconds: f32, amplitude: f32) -> Vec<f32> {
        (0..(RATE * seconds) as usize).map(|n| amplitude * (2.0 * PI * frequency * n as f32 / RATE).sin()).collect()
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn strength_zero_leaves_the_sound_untouched() {
        let original = tone(440.0, 0.2, 0.5);
        let mut buffer = original.clone();
        VhsTape::new().process(&mut buffer, 1, RATE, 0.0);
        assert_eq!(buffer, original);
    }

    #[test]
    fn the_tape_loses_the_high_frequencies_and_keeps_the_mids() {
        let mut high = tone(12_000.0, 1.0, 0.5);
        let mut mid = tone(800.0, 1.0, 0.5);
        VhsTape::new().process(&mut high, 1, RATE, 1.0);
        VhsTape::new().process(&mut mid, 1, RATE, 1.0);
        // Se mide pasada la primera décima de segundo, cuando los filtros ya se han asentado.
        let high_out = rms(&high[4800..]) / rms(&tone(12_000.0, 1.0, 0.5)[4800..]);
        let mid_out = rms(&mid[4800..]) / rms(&tone(800.0, 1.0, 0.5)[4800..]);
        assert!(high_out < 0.2, "los agudos deben apagarse: {high_out}");
        assert!(mid_out > 0.7, "los medios deben conservarse: {mid_out}");
    }

    #[test]
    fn the_pitch_wobbles_like_a_tape() {
        // Un tono de 1 kHz limpio tiene todos sus cruces por cero a 48 muestras de distancia. Con la
        // cinta esa distancia varía un poco: el tono sube y baja. Los cruces se miden entre muestras
        // (interpolando), porque el desvío es de una fracción de muestra.
        fn crossing_gaps(samples: &[f32]) -> Vec<f32> {
            let mut gaps = Vec::new();
            let mut last: Option<f32> = None;
            for n in 1..samples.len() {
                if samples[n - 1] < 0.0 && samples[n] >= 0.0 {
                    let at = (n - 1) as f32 + (-samples[n - 1]) / (samples[n] - samples[n - 1]);
                    if let Some(previous) = last {
                        gaps.push(at - previous);
                    }
                    last = Some(at);
                }
            }
            gaps
        }
        let spread = |gaps: &[f32]| {
            gaps.iter().cloned().fold(f32::MIN, f32::max) - gaps.iter().cloned().fold(f32::MAX, f32::min)
        };
        let clean = tone(1_000.0, 4.0, 0.5);
        let mut tape = clean.clone();
        VhsTape::new().process(&mut tape, 1, RATE, 1.0);
        let clean_spread = spread(&crossing_gaps(&clean[9_600..]));
        let tape_spread = spread(&crossing_gaps(&tape[9_600..]));
        assert!(clean_spread < 0.05, "el tono limpio no oscila: {clean_spread}");
        assert!(tape_spread > 0.15, "el tono con cinta debe oscilar: {tape_spread}");
    }

    #[test]
    fn silence_gets_a_faint_hiss_and_stays_bounded() {
        let mut buffer = vec![0.0f32; 48_000 * 2];
        VhsTape::new().process(&mut buffer, 2, RATE, 1.0);
        let level = rms(&buffer);
        assert!(level > 0.0005 && level < 0.02, "siseo audible pero suave: {level}");
        assert!(buffer.iter().all(|x| x.abs() <= 1.0 && x.is_finite()));
    }

    #[test]
    fn stereo_channels_keep_their_own_signal() {
        // Izquierda con tono y derecha en silencio: el siseo de la derecha no puede acercarse al tono.
        let left = tone(500.0, 0.5, 0.5);
        let mut buffer: Vec<f32> = left.iter().flat_map(|&l| [l, 0.0]).collect();
        VhsTape::new().process(&mut buffer, 2, RATE, 1.0);
        let l: Vec<f32> = buffer.chunks(2).map(|f| f[0]).collect();
        let r: Vec<f32> = buffer.chunks(2).map(|f| f[1]).collect();
        assert!(rms(&l[4800..]) > 10.0 * rms(&r[4800..]));
    }
}
