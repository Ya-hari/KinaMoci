//! Zenz を llama.cpp で動かす(読みからの採点と、貪欲生成)。
//!
//! プロンプトの形式は、AzooKeyKanaKanjiConverter(Zenzai)の `ZenzPromptBuilder.swift` と `ZenzContext.swift`
//! (コミット 6da8174)に合わせる。文脈なしでは、v2.5 と v3 は同じ形になる。
//!
//! ```text
//! <読み(カタカナ)><出力></s>
//! ```
//!
//! - 終わりのトークンは、文字列の `</s>` から引く(番号 3)。**GGUF の `eos_token_id`(2)は使わない**。
//!   2 は `<s>` で、元の設定(`config.json`)の誤り(元の Python のトークナイザでも `</s>` は 3)
//! - 空白は全角の空白にし、改行は取り除く
//! - トークン化は `add_special = true`・`parse_special = false`(このモデルは BOS を付けない設定)
//! - モデルの前処理名 `gpt2-small-japanese-char` は upstream の llama.cpp にないので、`gpt-2` に上書きする
//!   (元の Python のトークナイザと、トークン番号が一致することを確かめた)

use std::error::Error;
use std::num::NonZeroU32;
use std::path::Path;
use std::pin::pin;

use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::params::kv_overrides::ParamOverrideValue;
use llama_cpp_2::token::LlamaToken;

const INPUT_TAG: char = '\u{EE00}';
const OUTPUT_TAG: char = '\u{EE01}';
/// モデルが扱える、1 つの並びの長さ(位置の数)。
const MAX_POSITIONS: usize = 1024;
/// 一度に持てる、すべての候補を合わせたトークンの数。
const CONTEXT_CELLS: usize = 4096;
/// 同時に採点できる候補の数。
pub const MAX_CANDIDATES: usize = 24;

fn katakana(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'ぁ'..='ゖ' => char::from_u32(c as u32 + 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

fn preprocess(text: &str) -> String {
    text.replace(' ', "\u{3000}").replace('\n', "")
}

/// モデルを読み込む。
pub fn load_model(backend: &LlamaBackend, path: &Path) -> Result<LlamaModel, Box<dyn Error>> {
    let mut params = pin!(LlamaModelParams::default());
    let mut value = [0 as std::os::raw::c_char; 128];
    for (d, s) in value.iter_mut().zip(b"gpt-2") {
        *d = *s as std::os::raw::c_char;
    }
    params
        .as_mut()
        .append_kv_override(c"tokenizer.ggml.pre", ParamOverrideValue::Str(value));
    Ok(LlamaModel::load_from_file(backend, path, &params)?)
}

/// 推論の窓口。
pub struct Zenz<'m> {
    model: &'m LlamaModel,
    context: LlamaContext<'m>,
    /// 出力の終わり(`</s>`)
    end: LlamaToken,
}

fn log_softmax(logits: &[f32], id: usize) -> f64 {
    let max = logits.iter().copied().fold(f32::MIN, f32::max) as f64;
    let sum: f64 = logits.iter().map(|&x| (x as f64 - max).exp()).sum();
    logits[id] as f64 - max - sum.ln()
}

fn argmax(logits: &[f32]) -> usize {
    let mut best = 0;
    for (i, &v) in logits.iter().enumerate() {
        if v > logits[best] {
            best = i;
        }
    }
    best
}

impl<'m> Zenz<'m> {
    pub fn new(
        backend: &'m LlamaBackend,
        model: &'m LlamaModel,
        threads: i32,
    ) -> Result<Zenz<'m>, Box<dyn Error>> {
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(CONTEXT_CELLS as u32))
            .with_n_batch(CONTEXT_CELLS as u32)
            .with_n_ubatch(512)
            .with_n_seq_max(MAX_CANDIDATES as u32)
            // 候補ごとの並びが、読みの部分の計算結果を共有できるようにする
            .with_kv_unified(true)
            .with_n_threads(threads)
            .with_n_threads_batch(threads);
        let context = model.new_context(backend, params)?;
        let end = match model.vocab().tokenize(b"</s>", false, true)[..] {
            [token] => token,
            _ => return Err("このモデルの語彙に、1 つのトークンの </s> がありません".into()),
        };
        Ok(Zenz {
            model,
            context,
            end,
        })
    }

    fn prompt(&self, reading: &str) -> Vec<LlamaToken> {
        let text = preprocess(&format!("{INPUT_TAG}{}{OUTPUT_TAG}", katakana(reading)));
        self.model.vocab().tokenize(text.as_bytes(), true, false)
    }

    /// 出力(表記)のトークン。終わりの `</s>` を付ける。
    fn output(&self, text: &str) -> Vec<LlamaToken> {
        let mut tokens = self
            .model
            .vocab()
            .tokenize(preprocess(text).as_bytes(), false, false);
        tokens.push(self.end);
        tokens
    }

    /// 読みの部分を計算して、最後の位置の出力(次のトークンの分布)を返す。並びは 0 番に入る。
    fn decode_prompt(&mut self, prompt: &[LlamaToken]) -> Result<Vec<f32>, Box<dyn Error>> {
        self.context.clear_kv_cache();
        let mut batch = LlamaBatch::new(CONTEXT_CELLS, MAX_CANDIDATES as i32);
        for (i, &token) in prompt.iter().enumerate() {
            batch.add(token, i as i32, &[0], i + 1 == prompt.len())?;
        }
        self.context.decode(&mut batch)?;
        Ok(self.context.get_logits_ith(batch.n_tokens() - 1).to_vec())
    }

    /// 候補ごとの log P(表記 + `</s>` | 読み)(自然対数)。読みの部分の計算は、1 回だけにする。
    /// 長すぎて扱えない候補は `None`。
    pub fn score(
        &mut self,
        reading: &str,
        candidates: &[String],
    ) -> Result<Vec<Option<f64>>, Box<dyn Error>> {
        let prompt = self.prompt(reading);
        let outputs: Vec<Vec<LlamaToken>> = candidates.iter().map(|c| self.output(c)).collect();
        let mut scores: Vec<Option<f64>> = vec![None; candidates.len()];
        if prompt.len() >= MAX_POSITIONS {
            return Ok(scores);
        }
        let fits: Vec<usize> = (0..candidates.len())
            .filter(|&i| prompt.len() + outputs[i].len() <= MAX_POSITIONS)
            .collect();
        // まとめて計算できる量に分ける
        let mut start = 0;
        while start < fits.len() {
            let mut end = start;
            let mut cells = prompt.len();
            while end < fits.len()
                && end - start < MAX_CANDIDATES
                && cells + outputs[fits[end]].len() <= CONTEXT_CELLS
            {
                cells += outputs[fits[end]].len();
                end += 1;
            }
            if end == start {
                break;
            }
            let group = &fits[start..end];
            let first = self.decode_prompt(&prompt)?;
            for sequence in 1..group.len() {
                self.context
                    .copy_kv_cache_seq(0, sequence as i32, None, None)?;
            }
            let mut batch = LlamaBatch::new(CONTEXT_CELLS, MAX_CANDIDATES as i32);
            // 候補ごとの、バッチの中の位置
            let mut positions: Vec<Vec<i32>> = Vec::with_capacity(group.len());
            for (sequence, &i) in group.iter().enumerate() {
                let mut own = Vec::new();
                let output = &outputs[i];
                for (j, &token) in output[..output.len() - 1].iter().enumerate() {
                    own.push(batch.n_tokens());
                    batch.add(token, (prompt.len() + j) as i32, &[sequence as i32], true)?;
                }
                positions.push(own);
            }
            if batch.n_tokens() > 0 {
                self.context.decode(&mut batch)?;
            }
            for (sequence, &i) in group.iter().enumerate() {
                let output = &outputs[i];
                let mut total = log_softmax(&first, output[0].0 as usize);
                for j in 1..output.len() {
                    let logits = self.context.get_logits_ith(positions[sequence][j - 1]);
                    total += log_softmax(logits, output[j].0 as usize);
                }
                scores[i] = Some(total);
            }
            start = end;
        }
        Ok(scores)
    }

    /// 使い回しをしない採点(使い回しが同じ値になることの確認用)。
    pub fn score_naive(&mut self, reading: &str, candidate: &str) -> Result<f64, Box<dyn Error>> {
        let prompt = self.prompt(reading);
        let output = self.output(candidate);
        self.context.clear_kv_cache();
        let mut batch = LlamaBatch::new(CONTEXT_CELLS, MAX_CANDIDATES as i32);
        let all: Vec<LlamaToken> = prompt
            .iter()
            .chain(&output[..output.len() - 1])
            .copied()
            .collect();
        for (i, &token) in all.iter().enumerate() {
            batch.add(token, i as i32, &[0], true)?;
        }
        self.context.decode(&mut batch)?;
        Ok(output
            .iter()
            .enumerate()
            .map(|(j, t)| {
                let logits = self.context.get_logits_ith((prompt.len() - 1 + j) as i32);
                log_softmax(logits, t.0 as usize)
            })
            .sum())
    }

    /// 読みから、貪欲法で表記を生成する。終わり(`</s>`)まで出なければ `None`。
    pub fn greedy(&mut self, reading: &str) -> Result<Option<String>, Box<dyn Error>> {
        let prompt = self.prompt(reading);
        if prompt.len() >= MAX_POSITIONS {
            return Ok(None);
        }
        let limit = (reading.chars().count() * 2 + 10).min(MAX_POSITIONS - prompt.len());
        let mut logits = self.decode_prompt(&prompt)?;
        let mut bytes = Vec::new();
        let mut batch = LlamaBatch::new(CONTEXT_CELLS, MAX_CANDIDATES as i32);
        for step in 0..limit {
            let token = LlamaToken::new(argmax(&logits) as i32);
            if token == self.end {
                // 全角の空白は、入力の空白に戻す
                return Ok(Some(
                    String::from_utf8_lossy(&bytes).replace('\u{3000}', " "),
                ));
            }
            bytes.extend(self.model.vocab().token_to_piece(token, false, None));
            batch.clear();
            batch.add(token, (prompt.len() + step) as i32, &[0], true)?;
            self.context.decode(&mut batch)?;
            logits = self.context.get_logits_ith(0).to_vec();
        }
        Ok(None)
    }
}
