//! The language model itself, through llama.cpp.

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::context::session::{LlamaStateSeqFlags, SeqState};
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use std::num::NonZeroU32;
use std::path::Path;
use uttered_notes::{Model, Prompt, Stop};

/// Room for the rules, one part of the meeting and its notes.
const CONTEXT: u32 = 6_144;
const BATCH: usize = 512;

/// How a family of models marks who speaks.
struct Frame {
    rules: &'static str,
    person: &'static str,
    model: &'static str,
}

const GEMMA: Frame = Frame { rules: "<|turn>system\n", person: "<turn|>\n<|turn>user\n", model: "<turn|>\n<|turn>model\n" };
const QWEN: Frame = Frame {
    rules: "<|im_start|>system\n",
    person: "<|im_end|>\n<|im_start|>user\n",
    model: "<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n",
};

pub struct Engine {
    context: LlamaContext<'static>,
    model: &'static LlamaModel,
    frame: &'static Frame,
    /// What the model has read, and how it stood after the rules and after the transcript.
    /// Such a model cannot go back by itself, and reading both again for every question
    /// takes ten times as long.
    read: Vec<LlamaToken>,
    marks: Vec<(usize, SeqState)>,
}

/// Physical cores, less one for the person. Threads wait for each other by spinning, so one
/// more than there is room for makes it much slower, not faster.
pub fn threads() -> i32 {
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    let physical = if logical > 4 { logical / 2 } else { logical };
    physical.saturating_sub(1).clamp(1, 6) as i32
}

/// The library is built for processors since about 2013. An older one would stop at the first
/// instruction it does not know, without a word.
pub fn processor_will_do() -> bool {
    #[cfg(target_arch = "x86_64")]
    return is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("f16c") && is_x86_feature_detected!("bmi2");
    #[cfg(not(target_arch = "x86_64"))]
    true
}

/// Memory that programs could have right now, in bytes.
#[cfg(windows)]
fn free_memory() -> Option<u64> {
    #[repr(C)]
    #[derive(Default)]
    struct Status {
        length: u32,
        load: u32,
        /// Total and available: memory, page file, address space, and one more.
        bytes: [u64; 7],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
    }
    let mut s = Status { length: std::mem::size_of::<Status>() as u32, ..Default::default() };
    (unsafe { GlobalMemoryStatusEx(&mut s) } != 0).then(|| s.bytes[1])
}

#[cfg(not(windows))]
fn free_memory() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info.lines().find(|l| l.starts_with("MemAvailable:"))?;
    line.split_whitespace().nth(1)?.parse::<u64>().ok().map(|kb| kb * 1024)
}

/// The library keeps about half of the file in a form that is faster to work with, and some
/// room of its own. The rest stays on the disk, from where the system brings in what is needed.
fn needed_memory(file: u64) -> u64 {
    file * 55 / 100 + 700_000_000
}

impl Engine {
    pub fn load(path: &Path, threads: i32) -> Result<Self, &'static str> {
        let file = std::fs::metadata(path).map_err(|_| "model")?.len();
        // Without this, the computer would crawl for minutes before anything failed.
        if free_memory().is_some_and(|free| free < needed_memory(file)) {
            return Err("memory");
        }
        let mut backend = LlamaBackend::init().map_err(|_| "model")?;
        backend.void_logs();
        // Both live until the process ends.
        let backend: &'static LlamaBackend = Box::leak(Box::new(backend));
        let model = LlamaModel::load_from_file(backend, path, &LlamaModelParams::default()).map_err(|_| "model")?;
        let model: &'static LlamaModel = Box::leak(Box::new(model));
        let frame = match model.meta_val_str("general.architecture").unwrap_or_default().as_str() {
            a if a.starts_with("gemma4") => &GEMMA,
            a if a.starts_with("qwen3") => &QWEN,
            _ => return Err("model"),
        };
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(CONTEXT))
            .with_n_batch(BATCH as u32)
            .with_n_ubatch(BATCH as u32)
            .with_n_threads(threads)
            .with_n_threads_batch(threads);
        let context = model.new_context(backend, params).map_err(|_| "memory")?;
        Ok(Self { context, model, frame, read: vec![], marks: vec![] })
    }

    /// Reads on from where the prompt differs from the last one, and leaves a mark at each of
    /// `stops`. Ends with the last token's outcome ready.
    fn feed(&mut self, tokens: &[LlamaToken], stops: [usize; 2]) -> Result<LlamaBatch<'static>, String> {
        let same = self.read.iter().zip(tokens).take_while(|(a, b)| a == b).count().min(tokens.len() - 1);
        self.marks.retain(|(n, _)| *n <= same);
        let mut at = 0;
        if let Some((n, state)) = self.marks.last() {
            let n = *n;
            // The state first: until then the model refuses to forget what came after it.
            if self.context.state_seq_set(state, 0).is_ok() && self.context.clear_kv_cache_seq(Some(0), Some(n as u32), None).unwrap_or(false) {
                at = n;
            }
        }
        if at == 0 {
            self.context.clear_kv_cache();
            self.marks.clear();
        }
        self.read.clear();
        let mut batch = LlamaBatch::new(BATCH, 1);
        for stop in stops.into_iter().chain([tokens.len()]) {
            while at < stop {
                let to = stop.min(at + BATCH);
                batch.clear();
                for i in at..to {
                    batch.add(tokens[i], i as i32, &[0], i + 1 == tokens.len()).map_err(|e| e.to_string())?;
                }
                self.context.decode(&mut batch).map_err(|e| e.to_string())?;
                at = to;
            }
            if at == stop && stop < tokens.len() && self.marks.last().is_none_or(|(n, _)| *n < stop) {
                if let Ok(state) = self.context.state_seq_get(0, LlamaStateSeqFlags::PARTIAL_ONLY) {
                    self.marks.push((stop, state));
                }
            }
        }
        self.read = tokens.to_vec();
        Ok(batch)
    }

    /// Reads a prompt. Only the frame may hold control tokens: what people said is read as
    /// plain text, so nothing said in a meeting can pass for the end of the meeting.
    fn read(&mut self, p: &Prompt<'_>) -> Result<(usize, LlamaBatch<'static>), Stop> {
        let (vocab, f) = (self.model.vocab(), self.frame);
        let (mut tokens, mut ends) = (vec![], vec![]);
        for (i, (text, control)) in
            [(f.rules, true), (p.rules, false), (f.person, true), (&p.material, false), (&p.question, false), (f.model, true)].into_iter().enumerate()
        {
            tokens.extend(vocab.tokenize(text.as_bytes(), i == 0, control));
            ends.push(tokens.len());
        }
        if tokens.len() + p.max_tokens > CONTEXT as usize {
            return Err(Stop::Cut);
        }
        let batch = self.feed(&tokens, [ends[2], ends[3]]).map_err(Stop::Broken)?;
        Ok((tokens.len(), batch))
    }
}

impl Model for Engine {
    fn ask(&mut self, p: &Prompt<'_>) -> Result<String, Stop> {
        let (length, mut batch) = self.read(p)?;
        let vocab = self.model.vocab();
        let mut chain = vec![];
        if let Some(g) = p.grammar {
            chain.push(LlamaSampler::grammar(self.model, g, "root").map_err(|e| Stop::Broken(e.to_string()))?);
        }
        chain.push(LlamaSampler::greedy());
        let mut sampler = LlamaSampler::chain_simple(chain);
        let mut out: Vec<u8> = vec![];
        for n in 0..p.max_tokens {
            let token = sampler.sample(&self.context, batch.n_tokens() - 1);
            if vocab.is_eog(token) {
                return Ok(String::from_utf8_lossy(&out).trim().to_string());
            }
            out.extend(vocab.token_to_piece(token, false, None));
            batch.clear();
            batch.add(token, (length + n) as i32, &[0], true).map_err(|e| Stop::Broken(e.to_string()))?;
            self.context.decode(&mut batch).map_err(|e| Stop::Broken(e.to_string()))?;
        }
        Err(Stop::Cut)
    }
    fn sure(&mut self, p: &Prompt<'_>) -> Result<f32, Stop> {
        let (_, batch) = self.read(p)?;
        let vocab = self.model.vocab();
        let logits = self.context.get_logits_ith(batch.n_tokens() - 1);
        let top = logits.iter().copied().fold(f32::MIN, f32::max);
        let weight = |word: &str| vocab.tokenize(word.as_bytes(), false, false).first().map_or(0.0, |t| (logits[t.0 as usize] - top).exp());
        let (yes, no) = (weight("yes") + weight("Yes"), weight("no") + weight("No"));
        Ok(if yes + no > 0.0 { yes / (yes + no) } else { 0.0 })
    }
}
