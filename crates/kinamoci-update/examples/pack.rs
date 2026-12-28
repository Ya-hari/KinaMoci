//! 手で試す: 辞書パックの一覧を読んで確かめ、ID を付けたときは、そのパックを入れる(pkg.kinamoci.app を公開してから)。
//!
//! cargo run -p kinamoci-update --example pack -- pkg|github <mozc.kmcon> <置き場所> [ID]
use std::path::Path;
use std::sync::atomic::AtomicBool;

use kinamoci_dict::Connection;
use kinamoci_update::pack::{Host, Index, PackError, Source};

fn main() -> Result<(), PackError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, connection, dir, id @ ..] = &args[..] else {
        panic!("pkg|github <mozc.kmcon> <置き場所> [ID]");
    };
    let source = match &**source {
        "pkg" => Source::Pkg,
        "github" => Source::GitHub,
        _ => panic!("pkg か github"),
    };
    let connection = Connection::open(Path::new(connection)).expect("連接表を開ける");
    let host = Host {
        version: kinamoci_update::current_version(),
        pos_system_id: connection.pos_system_id(),
    };
    let dir = Path::new(dir);
    let index = Index::fetch(source, dir)?;
    println!("一覧: {}", index.generated());
    for pack in index.offers(&["names", "literature", "otaku"], &host) {
        println!(
            "{} 版 {}({} バイト、{})",
            pack.id, pack.pack_version, pack.size, pack.license
        );
        if id.contains(&pack.id) {
            let path = index.install(pack, dir, &AtomicBool::new(false), &mut |_| {})?;
            println!("置いた: {}", path.display());
        }
    }
    Ok(())
}
