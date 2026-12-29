//! 起動してすぐの変換の時間を測る(`docs/dev/ime.md` の「起動の直後」)。入力の中身は、固定の短い文だけ。
//!
//! ```text
//! cargo run --release -p kinamoci-server --example cold_start -- "C:\Program Files\KinaMoci\data" [--warm] [--packs <あとから入れたパックのフォルダ>]
//! ```

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use kinamoci_core::romaji::RomajiTable;
use kinamoci_core::session::{Key, KeyEvent, Session};
use kinamoci_server::engine;

fn convert(engine: &kinamoci_core::Converter, text: &str) -> f64 {
    let mut s = Session::new(Arc::new(RomajiTable::builtin()));
    let started = Instant::now();
    for c in text.chars() {
        s.send_key(&KeyEvent::new(Key::Char(c)), Some(engine));
    }
    s.send_key(&KeyEvent::new(Key::Space), Some(engine));
    started.elapsed().as_secs_f64() * 1000.0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = PathBuf::from(&args[0]);
    let warm = args.iter().any(|a| a == "--warm");
    let packs = args
        .iter()
        .position(|a| a == "--packs")
        .map(|i| PathBuf::from(&args[i + 1]));
    let t = Instant::now();
    let loaded = engine::load(&dir, packs.as_deref()).expect("engine");
    println!("dictionaries: {:?}", t.elapsed());
    for d in &loaded.dictionaries {
        println!("  {} (version {})", d.id, d.pack_version);
    }
    let converter = loaded.converter;
    if warm {
        let t = Instant::now();
        engine::warm_up(&converter);
        println!("warm_up (dictionary only): {:?}", t.elapsed());
    }
    let sentences = [
        "kyouhaiitenkidesune",
        "watashinonamaehananakanodesu",
        "kinouhaamegafutteita",
    ];
    for s in sentences {
        println!("no LM   {s}: {:.0} ms", convert(&converter, s));
    }
    let t = Instant::now();
    engine::load_language_model(&dir, &converter).unwrap();
    println!("language model: {:?}", t.elapsed());
    if warm {
        let t = Instant::now();
        engine::warm_up(&converter);
        println!("warm_up (with LM): {:?}", t.elapsed());
    }
    for s in sentences {
        println!("with LM {s}: {:.0} ms", convert(&converter, s));
    }
}
