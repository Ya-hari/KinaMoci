//! 手で試す・packs.yml で確かめる: 辞書パックの一覧を読んで確かめ、ID を付けたときは、そのパックを入れる。
//!
//! cargo run -p kinamoci-update --features trial --example pack -- pkg|github|trial:<名前> <KinaMoci の版> <mozc.kmcon か、品詞の体系の 16 桁> <置き場所> [ID…]
//! cargo run -p kinamoci-update --features trial --example pack -- check <KinaMoci の版> <同上> <index.json> [ID…](つながない)
//!
//! 版が先行版(1.1.0-rc.1)なら、先行版の一覧を読む。付けた ID のどれかが使えなければ、失敗する。
//! trial:<名前> は、公開の前の試し(https://pkg.kinamoci.app/test/<名前>/)から取る。
use std::path::Path;
use std::sync::atomic::AtomicBool;

use kinamoci_dict::Connection;
use kinamoci_update::Version;
use kinamoci_update::pack::{Host, Index, Source, Track};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, version, pos, place, ids @ ..] = &args[..] else {
        return Err(
            "pkg|github|trial:<名前>|check <版> <mozc.kmcon か 16 桁> <置き場所か index.json> [ID…]".into(),
        );
    };
    let host = Host {
        version: Version::parse(version)?,
        pos_system_id: match u64::from_str_radix(pos, 16) {
            Ok(id) if pos.len() == 16 => id,
            _ => Connection::open(Path::new(pos))?.pos_system_id(),
        },
    };
    let track = Track::of(&host.version);
    let place = Path::new(place);
    let index = match &**source {
        "pkg" => Index::fetch(Source::Pkg, track, place)?,
        "github" => Index::fetch(Source::GitHub, track, place)?,
        "check" => Index::check(&std::fs::read(place)?, track)?,
        other => match other.strip_prefix("trial:") {
            Some(name) => Index::fetch_trial(name, track, place)?,
            None => return Err("pkg か github か trial:<名前> か check".into()),
        },
    };
    println!("一覧: {}", index.generated());
    let known: Vec<&str> = match ids {
        [] => vec!["names", "literature", "otaku", "law", "it", "medical"],
        ids => ids.iter().map(String::as_str).collect(),
    };
    let offers = index.offers(&known, &host);
    for pack in &offers {
        println!(
            "{} 版 {}({} バイト、{})",
            pack.id, pack.pack_version, pack.size, pack.license
        );
        if source != "check" && ids.contains(&pack.id) {
            let path = index.install(pack, place, &AtomicBool::new(false), &mut |_| {})?;
            println!("置いた: {}", path.display());
        }
    }
    if offers.len() < ids.len() {
        return Err("使えないパックがあります".into());
    }
    Ok(())
}
