//! メッセージの区切り: **4 バイトの長さ(リトルエンディアン、本文のバイト数)+ 本文**(UTF-8 の JSON)。
//! 長さの上限は 1 MiB(`docs/dev/ipc.md`)。パイプの種類に依存しない(`Read` / `Write` なら使える)。

use std::io::{self, Read, Write};

/// 本文の長さの上限。
pub const MAX_MESSAGE_BYTES: u32 = 1 << 20;

/// 読み込みの失敗。
#[derive(Debug)]
pub enum FrameError {
    /// 長さが、上限を超えている(中身は読まない。このあと、つなぎ直すこと)
    TooLarge(u32),
    /// 長さや本文の途中で、相手が切れた
    Truncated,
    Io(io::Error),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameError::TooLarge(n) => write!(
                f,
                "メッセージが大きすぎます({n} バイト。上限 {MAX_MESSAGE_BYTES})"
            ),
            FrameError::Truncated => write!(f, "メッセージの途中で、接続が切れました"),
            FrameError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for FrameError {}

impl From<io::Error> for FrameError {
    fn from(e: io::Error) -> FrameError {
        FrameError::Io(e)
    }
}

/// 1 つのメッセージを書く。上限を超える本文は、書かずにエラーにする。
pub fn write_message<W: Write>(writer: &mut W, body: &[u8]) -> io::Result<()> {
    let len = u32::try_from(body.len())
        .ok()
        .filter(|&n| n <= MAX_MESSAGE_BYTES)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "メッセージが大きすぎます"))?;
    // 長さと本文を、1 回で書く(別々に書くと、相手に、途中の状態が見える)
    let mut buffer = Vec::with_capacity(4 + body.len());
    buffer.extend_from_slice(&len.to_le_bytes());
    buffer.extend_from_slice(body);
    writer.write_all(&buffer)?;
    writer.flush()
}

/// 1 つのメッセージを読む。メッセージの区切りで、相手が閉じたら `Ok(None)`。
pub fn read_message<R: Read>(reader: &mut R) -> Result<Option<Vec<u8>>, FrameError> {
    let mut header = [0u8; 4];
    let mut filled = 0;
    while filled < header.len() {
        match reader.read(&mut header[filled..]) {
            Ok(0) if filled == 0 => return Ok(None),
            Ok(0) => return Err(FrameError::Truncated),
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            // 相手が閉じたとき、パイプは、EOF ではなく、エラー(ERROR_BROKEN_PIPE)を返すことがある
            Err(e) if filled == 0 && is_closed(&e) => return Ok(None),
            Err(e) => return Err(e.into()),
        }
    }
    let len = u32::from_le_bytes(header);
    if len > MAX_MESSAGE_BYTES {
        return Err(FrameError::TooLarge(len));
    }
    let mut body = vec![0u8; len as usize];
    reader.read_exact(&mut body).map_err(|e| {
        if e.kind() == io::ErrorKind::UnexpectedEof || is_closed(&e) {
            FrameError::Truncated
        } else {
            FrameError::Io(e)
        }
    })?;
    Ok(Some(body))
}

/// 相手が閉じたことを表すエラーか(Windows の ERROR_BROKEN_PIPE = 109、ERROR_PIPE_NOT_CONNECTED = 233 を含む)。
fn is_closed(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
    ) || matches!(e.raw_os_error(), Some(109 | 233))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn round_trips_several_messages() {
        let mut bytes = Vec::new();
        write_message(&mut bytes, b"hello").unwrap();
        write_message(&mut bytes, "日本語".as_bytes()).unwrap();
        write_message(&mut bytes, b"").unwrap();
        let mut reader = Cursor::new(bytes);
        assert_eq!(read_message(&mut reader).unwrap().unwrap(), b"hello");
        assert_eq!(
            read_message(&mut reader).unwrap().unwrap(),
            "日本語".as_bytes()
        );
        assert_eq!(read_message(&mut reader).unwrap().unwrap(), b"");
        // 区切りで終わったら、None
        assert!(read_message(&mut reader).unwrap().is_none());
    }

    #[test]
    fn length_is_little_endian() {
        let mut bytes = Vec::new();
        write_message(&mut bytes, &[7u8; 258]).unwrap();
        assert_eq!(&bytes[..4], &[2, 1, 0, 0]);
    }

    #[test]
    fn too_large_is_rejected_on_both_sides() {
        let mut sink = Vec::new();
        let big = vec![0u8; MAX_MESSAGE_BYTES as usize + 1];
        assert!(write_message(&mut sink, &big).is_err());
        assert!(sink.is_empty(), "書かない");
        // ちょうど上限は、書ける
        let max = vec![0u8; MAX_MESSAGE_BYTES as usize];
        write_message(&mut sink, &max).unwrap();

        let header = (MAX_MESSAGE_BYTES + 1).to_le_bytes();
        let mut reader = Cursor::new(header.to_vec());
        assert!(
            matches!(read_message(&mut reader), Err(FrameError::TooLarge(n)) if n == MAX_MESSAGE_BYTES + 1)
        );
    }

    #[test]
    fn truncated_input_is_an_error() {
        // 長さの途中で切れた
        let mut reader = Cursor::new(vec![5u8, 0]);
        assert!(matches!(
            read_message(&mut reader),
            Err(FrameError::Truncated)
        ));
        // 本文の途中で切れた
        let mut reader = Cursor::new(vec![5u8, 0, 0, 0, b'a', b'b']);
        assert!(matches!(
            read_message(&mut reader),
            Err(FrameError::Truncated)
        ));
    }
}
