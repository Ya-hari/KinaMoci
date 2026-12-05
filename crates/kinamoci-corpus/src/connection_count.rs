//! 学習用の aligned レコードから品詞間の連接コストを数え直す。

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

use flate2::read::GzDecoder;
use kinamoci_dict::{Connection, ConnectionBuilder};

use crate::record::Record;

const SCALE: f64 = 1000.0;
const ALPHA: f64 = 0.1;
const MAX_COST: i16 = 12_000;

#[derive(Debug, Default)]
pub struct Report {
    pub records: u64,
    pub transitions: u64,
    pub distinct_transitions: usize,
}

/// 学習用(train)の語列から P(next-left | previous-right) を推定して `.kmcon` を書く。
/// held-out レコードは必ず除外する。
pub fn count_connections(
    inputs: &[impl AsRef<Path>],
    base: &Connection,
    output: &Path,
) -> Result<Report, Box<dyn std::error::Error>> {
    if inputs.is_empty() {
        return Err(
            "入力ファイルがありません。realign 済みの aligned-*.tsv.gz を指定してください".into(),
        );
    }
    let size = base.pos_name_count();
    let mut counts: HashMap<(u16, u16), u64> = HashMap::new();
    let mut row_totals = vec![0u64; size];
    let mut report = Report::default();

    for path in inputs {
        let file = File::open(path)?;
        let reader: Box<dyn std::io::Read> = if path.as_ref().extension().is_some_and(|e| e == "gz")
        {
            Box::new(GzDecoder::new(file))
        } else {
            Box::new(file)
        };
        for line in BufReader::new(reader).lines() {
            let line = line?;
            let Some(record) = Record::parse(&line) else {
                return Err(
                    format!("aligned レコードを読めません: {}", path.as_ref().display()).into(),
                );
            };
            if record.held {
                continue;
            }
            report.records += 1;
            let mut previous_right = 0u16;
            for word in &record.words {
                add(
                    &mut counts,
                    &mut row_totals,
                    size,
                    previous_right,
                    word.left_id,
                )?;
                previous_right = word.right_id;
            }
            add(&mut counts, &mut row_totals, size, previous_right, 0)?;
        }
    }

    report.transitions = counts.values().sum();
    report.distinct_transitions = counts.len();
    let mut builder = ConnectionBuilder::new(size, size, base.pos_system_id());
    builder.set_pos_names(
        (0..size)
            .map(|id| base.pos_name(id as u16).unwrap_or("").to_string())
            .collect(),
    );
    builder.set_meta_json(format!(
        r#"{{"format":"kinamoci-meta","version":0,"name":"corpus-connection","domain":"connection","description":"コーパスから推定した品詞連接コスト"}}"#
    ));

    for right in 0..size {
        let total = row_totals[right] as f64;
        for left in 0..size {
            let count = counts
                .get(&(right as u16, left as u16))
                .copied()
                .unwrap_or(0) as f64;
            let probability = (count + ALPHA) / (total + ALPHA * size as f64);
            let cost = (-probability.ln() * SCALE)
                .round()
                .clamp(0.0, f64::from(MAX_COST)) as i16;
            builder.set(right, left, cost)?;
        }
    }

    let bytes = builder.build()?;
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut writer = BufWriter::new(File::create(output)?);
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(report)
}

fn add(
    counts: &mut HashMap<(u16, u16), u64>,
    totals: &mut [u64],
    size: usize,
    right: u16,
    left: u16,
) -> Result<(), Box<dyn std::error::Error>> {
    if right as usize >= size || left as usize >= size {
        return Err(format!("品詞ID ({right}, {left}) が連接表の範囲外です").into());
    }
    *counts.entry((right, left)).or_default() += 1;
    totals[right as usize] += 1;
    Ok(())
}
