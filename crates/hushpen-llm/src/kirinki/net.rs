//! The forward pass of `ElectraForTokenClassification` on the CPU, from a `safetensors` file.
//!
//! Plain Rust, so it builds for every target. The dot products keep 8 independent sums, which
//! the compiler turns into SIMD (NEON, SSE) with no `unsafe` code and no target feature.

use crate::backend::CancelFlag;
use serde_json::Value;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Sums kept apart in a dot product. Every input width of the model is a multiple of it.
const LANES: usize = 8;
/// Multiplications below which one layer is not worth a second thread.
const PARALLEL_FROM: usize = 2_000_000;
/// The largest header a model file may have.
const MAX_HEADER: u64 = 1 << 20;

const VOCAB: usize = 30_528;
const POSITIONS: usize = 512;
const EMBEDDING: usize = 128;
const HIDDEN: usize = 256;
const HEADS: usize = 4;
const HEAD: usize = HIDDEN / HEADS;
const INTERMEDIATE: usize = 1024;
const LAYERS: usize = 12;
/// Edit labels of the classifier.
pub const LABELS: usize = 16;
const EPSILON: f32 = 1e-12;

struct Linear {
    weight: Vec<f32>,
    bias: Vec<f32>,
    inputs: usize,
}

struct Norm {
    weight: Vec<f32>,
    bias: Vec<f32>,
}

struct Layer {
    query: Linear,
    key: Linear,
    value: Linear,
    attention_out: Linear,
    attention_norm: Norm,
    up: Linear,
    down: Linear,
    norm: Norm,
}

pub struct Net {
    words: Vec<f32>,
    positions: Vec<f32>,
    types: Vec<f32>,
    embedding_norm: Norm,
    project: Linear,
    layers: Vec<Layer>,
    classifier: Linear,
    threads: usize,
}

/// The tensors of an open `safetensors` file, read one at a time.
struct Tensors {
    file: File,
    header: Value,
    data_start: u64,
}

impl Tensors {
    fn open(path: &Path) -> Result<Self, String> {
        let mut file = File::open(path).map_err(|failure| failure.to_string())?;
        let mut length = [0; 8];
        file.read_exact(&mut length)
            .map_err(|_| "not a model file")?;
        let length = u64::from_le_bytes(length);
        if length > MAX_HEADER {
            return Err("not a model file".into());
        }
        let mut header = vec![0; length as usize];
        file.read_exact(&mut header)
            .map_err(|_| "the model file is cut off")?;
        Ok(Self {
            file,
            header: serde_json::from_slice(&header).map_err(|_| "not a model file")?,
            data_start: 8 + length,
        })
    }

    fn read(&mut self, name: &str, shape: &[usize]) -> Result<Vec<f32>, String> {
        let wrong = || format!("the model file has no usable tensor '{name}'");
        let tensor = self.header.get(name).ok_or_else(wrong)?;
        let found: Option<Vec<u64>> = tensor["shape"]
            .as_array()
            .map(|sides| sides.iter().filter_map(Value::as_u64).collect());
        let wanted: Vec<u64> = shape.iter().map(|side| *side as u64).collect();
        let start = tensor["data_offsets"][0].as_u64().ok_or_else(wrong)?;
        let end = tensor["data_offsets"][1].as_u64().ok_or_else(wrong)?;
        let bytes = shape.iter().product::<usize>() * 4;
        if tensor["dtype"] != "F32"
            || found != Some(wanted)
            || end.checked_sub(start) != Some(bytes as u64)
        {
            return Err(wrong());
        }
        let mut raw = vec![0; bytes];
        self.file
            .seek(SeekFrom::Start(self.data_start.saturating_add(start)))
            .and_then(|_| self.file.read_exact(&mut raw))
            .map_err(|_| "the model file is cut off")?;
        let (values, _) = raw.as_chunks::<4>();
        Ok(values
            .iter()
            .map(|value| f32::from_le_bytes(*value))
            .collect())
    }

    fn linear(&mut self, name: &str, inputs: usize, outputs: usize) -> Result<Linear, String> {
        Ok(Linear {
            weight: self.read(&format!("{name}.weight"), &[outputs, inputs])?,
            bias: self.read(&format!("{name}.bias"), &[outputs])?,
            inputs,
        })
    }

    fn norm(&mut self, name: &str, width: usize) -> Result<Norm, String> {
        Ok(Norm {
            weight: self.read(&format!("{name}.weight"), &[width])?,
            bias: self.read(&format!("{name}.bias"), &[width])?,
        })
    }
}

impl Net {
    pub fn load(path: &Path, threads: usize) -> Result<Self, String> {
        let mut tensors = Tensors::open(path)?;
        let embeddings = "electra.embeddings";
        let mut layers = Vec::with_capacity(LAYERS);
        for index in 0..LAYERS {
            let layer = format!("electra.encoder.layer.{index}");
            let own = format!("{layer}.attention.self");
            let out = format!("{layer}.attention.output");
            layers.push(Layer {
                query: tensors.linear(&format!("{own}.query"), HIDDEN, HIDDEN)?,
                key: tensors.linear(&format!("{own}.key"), HIDDEN, HIDDEN)?,
                value: tensors.linear(&format!("{own}.value"), HIDDEN, HIDDEN)?,
                attention_out: tensors.linear(&format!("{out}.dense"), HIDDEN, HIDDEN)?,
                attention_norm: tensors.norm(&format!("{out}.LayerNorm"), HIDDEN)?,
                up: tensors.linear(&format!("{layer}.intermediate.dense"), HIDDEN, INTERMEDIATE)?,
                down: tensors.linear(&format!("{layer}.output.dense"), INTERMEDIATE, HIDDEN)?,
                norm: tensors.norm(&format!("{layer}.output.LayerNorm"), HIDDEN)?,
            });
        }
        Ok(Self {
            words: tensors.read(
                &format!("{embeddings}.word_embeddings.weight"),
                &[VOCAB, EMBEDDING],
            )?,
            positions: tensors.read(
                &format!("{embeddings}.position_embeddings.weight"),
                &[POSITIONS, EMBEDDING],
            )?,
            types: tensors.read(
                &format!("{embeddings}.token_type_embeddings.weight"),
                &[2, EMBEDDING],
            )?,
            embedding_norm: tensors.norm(&format!("{embeddings}.LayerNorm"), EMBEDDING)?,
            project: tensors.linear("electra.embeddings_project", EMBEDDING, HIDDEN)?,
            layers,
            classifier: tensors.linear("classifier", HIDDEN, LABELS)?,
            threads: threads.clamp(
                1,
                std::thread::available_parallelism().map_or(1, usize::from),
            ),
        })
    }

    /// [`LABELS`] scores for each token of `ids`, or `None` when cancelled. `ids` is at most
    /// 512 long and holds vocabulary ids.
    pub fn logits(&self, ids: &[u32], cancel: &CancelFlag) -> Option<Vec<f32>> {
        let mut embedded = Vec::with_capacity(ids.len() * EMBEDDING);
        for (position, id) in ids.iter().enumerate() {
            let word = &self.words[*id as usize * EMBEDDING..][..EMBEDDING];
            let place = &self.positions[position * EMBEDDING..][..EMBEDDING];
            embedded.extend(
                word.iter()
                    .zip(place)
                    .zip(&self.types[..EMBEDDING])
                    .map(|((word, place), kind)| word + place + kind),
            );
        }
        self.embedding_norm.apply(&mut embedded);
        let mut state = self.project.apply(&embedded, self.threads);
        for layer in &self.layers {
            if cancel.is_cancelled() {
                return None;
            }
            let attended = attention(
                &layer.query.apply(&state, self.threads),
                &layer.key.apply(&state, self.threads),
                &layer.value.apply(&state, self.threads),
            );
            let mut middle = layer.attention_out.apply(&attended, self.threads);
            add(&mut middle, &state);
            layer.attention_norm.apply(&mut middle);
            let mut up = layer.up.apply(&middle, self.threads);
            for value in &mut up {
                *value = gelu(*value);
            }
            state = layer.down.apply(&up, self.threads);
            add(&mut state, &middle);
            layer.norm.apply(&mut state);
        }
        Some(self.classifier.apply(&state, self.threads))
    }
}

impl Linear {
    /// `x` is rows of `inputs` values; the result is rows of one value per bias.
    fn apply(&self, x: &[f32], threads: usize) -> Vec<f32> {
        let rows = x.len() / self.inputs;
        let outputs = self.bias.len();
        let mut out = vec![0.0; rows * outputs];
        if threads > 1 && rows > 1 && rows * self.inputs * outputs >= PARALLEL_FROM {
            let share = rows.div_ceil(threads);
            std::thread::scope(|scope| {
                for (x, out) in x
                    .chunks(share * self.inputs)
                    .zip(out.chunks_mut(share * outputs))
                {
                    scope.spawn(move || self.rows(x, out));
                }
            });
        } else {
            self.rows(x, &mut out);
        }
        out
    }

    fn rows(&self, x: &[f32], out: &mut [f32]) {
        for (x, out) in x
            .chunks_exact(self.inputs)
            .zip(out.chunks_exact_mut(self.bias.len()))
        {
            // Four outputs at a time read `x` once for all of them.
            let mut blocks = self.weight.chunks_exact(self.inputs * 4);
            let mut done = 0;
            for block in &mut blocks {
                for sum in dot4(x, block) {
                    out[done] = sum + self.bias[done];
                    done += 1;
                }
            }
            for row in blocks.remainder().chunks_exact(self.inputs) {
                out[done] = dot(x, row) + self.bias[done];
                done += 1;
            }
        }
    }
}

impl Norm {
    fn apply(&self, x: &mut [f32]) {
        for row in x.chunks_exact_mut(self.weight.len()) {
            let count = row.len() as f32;
            let mean = row.iter().sum::<f32>() / count;
            let variance = row.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / count;
            let scale = 1.0 / (variance + EPSILON).sqrt();
            for ((value, weight), bias) in row.iter_mut().zip(&self.weight).zip(&self.bias) {
                *value = (*value - mean) * scale * weight + bias;
            }
        }
    }
}

fn sum_lanes(lanes: [f32; LANES]) -> f32 {
    lanes.iter().sum()
}

/// `x` in groups of [`LANES`]; every width of the model divides evenly.
fn lanes_of(x: &[f32]) -> &[[f32; LANES]] {
    x.as_chunks().0
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0.0; LANES];
    for (a, b) in lanes_of(a).iter().zip(lanes_of(b)) {
        for i in 0..LANES {
            lanes[i] += a[i] * b[i];
        }
    }
    sum_lanes(lanes)
}

/// The dot products of `x` with the four rows of `block`.
fn dot4(x: &[f32], block: &[f32]) -> [f32; 4] {
    let (first, second) = block.split_at(x.len() * 2);
    let (a, b) = first.split_at(x.len());
    let (c, d) = second.split_at(x.len());
    let mut lanes = [[0.0; LANES]; 4];
    for ((((x, a), b), c), d) in lanes_of(x)
        .iter()
        .zip(lanes_of(a))
        .zip(lanes_of(b))
        .zip(lanes_of(c))
        .zip(lanes_of(d))
    {
        for i in 0..LANES {
            lanes[0][i] += x[i] * a[i];
            lanes[1][i] += x[i] * b[i];
            lanes[2][i] += x[i] * c[i];
            lanes[3][i] += x[i] * d[i];
        }
    }
    lanes.map(sum_lanes)
}

fn add(x: &mut [f32], other: &[f32]) {
    for (x, other) in x.iter_mut().zip(other) {
        *x += other;
    }
}

/// Self-attention over rows of [`HIDDEN`] values. There is no padding, so there is no mask.
fn attention(query: &[f32], key: &[f32], value: &[f32]) -> Vec<f32> {
    let rows = query.len() / HIDDEN;
    let scale = 1.0 / (HEAD as f32).sqrt();
    let mut out = vec![0.0; query.len()];
    let mut scores = vec![0.0; rows];
    let (queries, _) = query.as_chunks::<HIDDEN>();
    let (keys, _) = key.as_chunks::<HIDDEN>();
    let (values, _) = value.as_chunks::<HIDDEN>();
    let (outs, _) = out.as_chunks_mut::<HIDDEN>();
    for (query, out) in queries.iter().zip(outs) {
        for head in 0..HEADS {
            let span = head * HEAD..(head + 1) * HEAD;
            for (score, key) in scores.iter_mut().zip(keys) {
                *score = dot(&query[span.clone()], &key[span.clone()]) * scale;
            }
            softmax(&mut scores);
            for (score, value) in scores.iter().zip(values) {
                for (out, value) in out[span.clone()].iter_mut().zip(&value[span.clone()]) {
                    *out += score * value;
                }
            }
        }
    }
    out
}

pub fn softmax(x: &mut [f32]) {
    let top = x.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut total = 0.0;
    for value in x.iter_mut() {
        *value = (*value - top).exp();
        total += *value;
    }
    for value in x.iter_mut() {
        *value /= total;
    }
}

/// The exact GELU, with the error function of Abramowitz and Stegun 7.1.26 (error below 2e-7).
fn gelu(x: f32) -> f32 {
    let z = x.abs() * std::f32::consts::FRAC_1_SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let poly = t
        * (0.254_829_6
            + t * (-0.284_496_72 + t * (1.421_413_8 + t * (-1.453_152 + t * 1.061_405_4))));
    let erf = (1.0 - poly * (-z * z).exp()).copysign(x);
    0.5 * x * (1.0 + erf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gelu_matches_the_error_function_form() {
        // Values of x * Phi(x).
        for (x, wanted) in [
            (-2.0_f32, -0.045_500_26_f32),
            (-0.5, -0.154_268_77),
            (0.0, 0.0),
            (1.0, 0.841_344_7),
            (3.0, 2.995_950_3),
        ] {
            assert!((gelu(x) - wanted).abs() < 1e-5, "{x}: {}", gelu(x));
        }
    }

    #[test]
    fn a_linear_layer_is_the_same_on_one_and_on_many_threads() {
        let (inputs, outputs, rows) = (256, 7, 1200);
        let value = |i: usize| (i % 17) as f32 - 8.0;
        let layer = Linear {
            weight: (0..inputs * outputs).map(value).collect(),
            bias: (0..outputs).map(value).collect(),
            inputs,
        };
        let x: Vec<f32> = (0..rows * inputs).map(value).collect();
        let one = layer.apply(&x, 1);
        assert_eq!(one, layer.apply(&x, 4));
        for ((got, row), bias) in one.iter().zip(layer.weight.chunks(inputs)).zip(&layer.bias) {
            let plain: f32 = x[..inputs].iter().zip(row).map(|(a, b)| a * b).sum();
            assert_eq!(*got, plain + bias);
        }
    }

    #[test]
    fn a_file_that_is_no_model_is_refused() {
        let file = tempfile::NamedTempFile::new().expect("temp file");
        std::fs::write(file.path(), b"GGUF and some more bytes").expect("write");
        assert!(Net::load(file.path(), 1).is_err());
    }
}
