//! Flat files in the plugin's data folder, via WASI 0.3.

use wasip3::filesystem::{
    preopens,
    types::{DescriptorFlags, ErrorCode, OpenFlags, PathFlags},
};
use wasip3::{wit_bindgen::StreamResult, wit_stream};

const MAX_READ: usize = 1 << 20;

async fn open(
    name: &str,
    open: OpenFlags,
    flags: DescriptorFlags,
) -> Result<wasip3::filesystem::types::Descriptor, ErrorCode> {
    let (dir, _) = preopens::get_directories()
        .into_iter()
        .find(|(_, n)| n == "data")
        .ok_or(ErrorCode::Access)?;
    dir.open_at(PathFlags::empty(), name.to_string(), open, flags)
        .await
}

/// `Ok(None)` when the file does not exist.
pub async fn read(name: &str) -> Result<Option<String>, String> {
    let file = match open(name, OpenFlags::empty(), DescriptorFlags::READ).await {
        Ok(file) => file,
        Err(ErrorCode::NoEntry) => return Ok(None),
        Err(e) => return Err(format!("cannot open {name}: {e:?}")),
    };
    let (mut stream, done) = file.read_via_stream(0);
    let mut data = Vec::new();
    loop {
        let (result, chunk) = stream.read(Vec::with_capacity(8192)).await;
        data.extend_from_slice(&chunk);
        if data.len() > MAX_READ {
            return Err(format!("{name} is too large"));
        }
        if matches!(result, StreamResult::Dropped) {
            break;
        }
    }
    done.await
        .map_err(|e| format!("cannot read {name}: {e:?}"))?;
    String::from_utf8(data)
        .map(Some)
        .map_err(|_| format!("{name} is not UTF-8"))
}

pub async fn write(name: &str, data: Vec<u8>) -> Result<(), String> {
    let fail = |e: ErrorCode| format!("cannot write {name}: {e:?}");
    let file = open(
        name,
        OpenFlags::CREATE | OpenFlags::TRUNCATE,
        DescriptorFlags::WRITE,
    )
    .await
    .map_err(fail)?;
    let (mut tx, rx) = wit_stream::new();
    let done = file.write_via_stream(rx, 0);
    let send = async move {
        tx.write_all(data).await;
        drop(tx);
    };
    let (result, ()) = futures::join!(std::future::IntoFuture::into_future(done), send);
    result.map_err(fail)
}
