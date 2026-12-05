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

#[derive(Default)]
struct Counts {
    transitions: HashMap<(u16, u16), u64>,
    row_totals: Vec<u64>,
    records: u64,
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
    let paths: Vec<_> = inputs
        .iter()
        .map(|path| path.as_ref().to_path_buf())
        .collect();
    let workers = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .min(paths.len());
    let chunk_size = paths.len().div_ceil(workers);
    let chunks: Vec<Vec<_>> = paths.chunks(chunk_size).map(<[_]>::to_vec).collect();
    let mut total = Counts {
        row_totals: vec![0; size],
        ..Counts::default()
    };

    eprintln!(
        "連接集計: {} ファイルを最大 {} スレッドで処理します",
        paths.len(),
        chunks.len()
    );
    let partials = std::thread::scope(|scope| {
        let handles: Vec<_> = chunks
            .into_iter()
            .map(|chunk| scope.spawn(move || count_files(&chunk, size)))
            .collect();
        let mut partials = Vec::with_capacity(handles.len());
        for (index, handle) in handles.into_iter().enumerate() {
            let counts = handle
                .join()
                .map_err(|_| "連接集計スレッドが異常終了しました".to_string())??;
            eprintln!(
                "連接集計: {}/{} グループ完了",
                index + 1,
                workers.min(paths.len())
            );
            partials.push(counts);
        }
        Ok::<_, String>(partials)
    })
    .map_err(std::io::Error::other)?;

    for partial in partials {
        total.records += partial.records;
        for (key, count) in partial.transitions {
            *total.transitions.entry(key).or_default() += count;
        }
        for (sum, count) in total.row_totals.iter_mut().zip(partial.row_totals) {
            *sum += count;
        }
    }
    let mut report = Report {
        records: total.records,
        ..Report::default()
    };

    report.transitions = total.transitions.values().sum();
    report.distinct_transitions = total.transitions.len();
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
        let row_total = total.row_totals[right] as f64;
        for left in 0..size {
            let count = total
                .transitions
                .get(&(right as u16, left as u16))
                .copied()
                .unwrap_or(0) as f64;
            let probability = (count + ALPHA) / (row_total + ALPHA * size as f64);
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

fn count_files(paths: &[std::path::PathBuf], size: usize) -> Result<Counts, String> {
    let mut counts = Counts {
        row_totals: vec![0; size],
        ..Counts::default()
    };
    for path in paths {
        let file = File::open(path).map_err(|e| format!("{} を開けません: {e}", path.display()))?;
        let reader: Box<dyn std::io::Read> = if path.extension().is_some_and(|e| e == "gz") {
            Box::new(GzDecoder::new(file))
        } else {
            Box::new(file)
        };
        for (line_no, line) in BufReader::new(reader).lines().enumerate() {
            let line = line.map_err(|e| format!("{}:{}: {e}", path.display(), line_no + 1))?;
            let record = Record::parse(&line).ok_or_else(|| {
                format!(
                    "aligned レコードを読めません: {}:{}",
                    path.display(),
                    line_no + 1
                )
            })?;
            if record.held {
                continue;
            }
            counts.records += 1;
            let mut previous_right = 0u16;
            for word in &record.words {
                add(
                    &mut counts.transitions,
                    &mut counts.row_totals,
                    size,
                    previous_right,
                    word.left_id,
                )?;
                previous_right = word.right_id;
            }
            add(
                &mut counts.transitions,
                &mut counts.row_totals,
                size,
                previous_right,
                0,
            )?;
        }
    }
    Ok(counts)
}

fn add(
    counts: &mut HashMap<(u16, u16), u64>,
    totals: &mut [u64],
    size: usize,
    right: u16,
    left: u16,
) -> Result<(), String> {
    if right as usize >= size || left as usize >= size {
        return Err(format!("品詞ID ({right}, {left}) が連接表の範囲外です"));
    }
    *counts.entry((right, left)).or_default() += 1;
    totals[right as usize] += 1;
    Ok(())
}
