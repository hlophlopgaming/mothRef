// SPDX-License-Identifier: GPL-3.0-or-later
use std::{
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
    sync::{Arc, atomic::AtomicBool},
};

fn vector_pdf() -> Vec<u8> {
    pdf_with_page(
        "1 0 0 rg 0 0 20 40 re f",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 20 40] /Rotate 90 /Resources << >> /Contents 4 0 R >>",
    )
}

/// One page with a configurable content stream and page dictionary.
fn pdf_with_page(drawing: &str, page: &str) -> Vec<u8> {
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let contents = format!(
        "<< /Length {} >>\nstream\n{drawing}\nendstream",
        drawing.len()
    );
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        page,
        contents.as_str(),
    ];
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1).unwrap();
    }
    let xref = pdf.len();
    write!(pdf, "xref\n0 5\n0000000000 65535 f \n").unwrap();
    for offset in offsets {
        writeln!(pdf, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(
        pdf,
        "trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF"
    )
    .unwrap();
    pdf
}

/// A page with enough rectangles that a 4096 px render outlasts the watcher's
/// cancellation tick, so the test can kill the worker mid-render.
fn heavy_pdf() -> Vec<u8> {
    let mut drawing = String::new();
    for index in 0..20_000 {
        let y = (index % 40) as f32 * 2.5;
        drawing.push_str(&format!("0.5 0.5 0.5 rg 0.5 {y} 1.5 1.5 re f "));
    }
    pdf_with_page(
        &drawing,
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Resources << >> /Contents 4 0 R >>",
    )
}

fn worker(input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_mothref"))
        .arg("--pdf-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn worker_reports_rotated_dimensions_and_renders_the_same_page_at_two_sizes() {
    let pdf = vector_pdf();
    let executable = Path::new(env!("CARGO_BIN_EXE_mothref"));
    let mut document =
        moth_platform::pdf::Document::open(executable, pdf.as_slice(), pdf.len() as u64).unwrap();
    assert_eq!(document.pages(), &[[40.0, 20.0]]);
    for side in [16_u16, 8] {
        let bitmap = document.render(0, side).unwrap();
        assert_eq!(
            [bitmap.width, bitmap.height],
            [u32::from(side), u32::from(side / 2)]
        );
        assert_eq!(
            bitmap.bytes,
            [255, 0, 0, 255].repeat(usize::from(side * side / 2))
        );
    }
}

#[test]
fn a_cancelled_sibling_request_does_not_fail_a_wanted_one() {
    // A stale cancelled request can kill the shared worker process while a
    // wanted request waits for the same pooled document. The wanted request
    // must reopen the document and succeed instead of failing once.
    let storage = Arc::new(Bytes { pdf: heavy_pdf() });
    let pool = moth_platform::pdf::Pool::new(
        storage,
        Path::new(env!("CARGO_BIN_EXE_mothref")).to_path_buf(),
    );
    pool.decode(request(32, None), None).unwrap();

    let cancelled = Arc::new(AtomicBool::new(true));
    let killed = std::thread::scope(|scope| {
        let killer = scope.spawn(|| pool.decode(request(4096, None), Some(cancelled)));
        // Let the killer hold the document while the wanted request arrives,
        // so both share the same process before the cancellation kills it.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let wanted = pool.decode(request(4096, None), None);
        (killer.join().unwrap(), wanted)
    });
    assert!(
        killed.0.is_err(),
        "the cancelled request must be interrupted"
    );
    let (mip, _) = killed.1.unwrap();
    assert_eq!([mip.width, mip.height], [4096, 4096]);
}

#[test]
fn worker_rejects_an_oversized_frame_before_reading_any_document_bytes() {
    let output = worker(&u32::MAX.to_le_bytes());
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("PDF exceeds the input budget"), "{error}");
}

struct Bytes {
    pdf: Vec<u8>,
}

impl moth_format::Storage for Bytes {
    fn open(&self, handle: moth_format::Handle) -> std::io::Result<Box<dyn moth_format::ReadSeek>> {
        if handle.0 != 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "unknown handle",
            ));
        }
        Ok(Box::new(std::io::Cursor::new(self.pdf.clone())))
    }

    fn append(&self, _: moth_format::Handle) -> std::io::Result<Box<dyn std::io::Write + Send>> {
        unreachable!("the decode pool never appends")
    }

    fn sync(&self, _: moth_format::Handle) -> std::io::Result<()> {
        Ok(())
    }
}

fn pool() -> moth_platform::pdf::Pool {
    moth_platform::pdf::Pool::new(
        Arc::new(Bytes { pdf: vector_pdf() }),
        Path::new(env!("CARGO_BIN_EXE_mothref")).to_path_buf(),
    )
}

fn request(side: u32, tile: Option<moth_io::tiles::Tile>) -> moth_io::Request {
    moth_io::Request {
        pdf_page: Some(0),
        tile,
        handle: moth_format::Handle(0),
        side,
        format: moth_io::ImageFormat::Rgba8,
        blob: Some(moth_scene::BlobId::from_bytes([7; 32])),
    }
}

#[test]
fn pool_rasterizes_previews_and_tiles_of_a_stored_pdf() {
    let pool = pool();
    let (mip, original) = pool.decode(request(32, None), None).unwrap();
    assert_eq!([mip.width, mip.height], [32, 16]);
    assert_eq!(original[1], original[0] / 2);
    let tile = moth_io::tiles::Tile {
        level: 5,
        x: 0,
        y: 0,
    };
    let (mip, _) = pool
        .decode(request(moth_io::tiles::SIDE, Some(tile)), None)
        .unwrap();
    assert_eq!(
        [mip.width, mip.height],
        [moth_io::tiles::SIDE, moth_io::tiles::SIDE]
    );
    // A repeated request reuses the parsed document instead of reopening it.
    let (mip, _) = pool.decode(request(16, None), None).unwrap();
    assert_eq!([mip.width, mip.height], [16, 8]);
}

#[test]
fn pool_cancels_an_interrupted_request_without_spawning_a_worker() {
    let pool = pool();
    let cancel = Arc::new(AtomicBool::new(true));
    let error = pool.decode(request(32, None), Some(cancel)).err().unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
}

#[test]
fn a_third_document_reclaims_an_idle_pooled_one() {
    // Three boards sharing the two-process budget: opening the third document
    // must evict the least recently used idle one instead of timing out.
    let pools = (0..3).map(|_| pool()).collect::<Vec<_>>();
    for pool in &pools {
        let (mip, _) = pool.decode(request(32, None), None).unwrap();
        assert_eq!([mip.width, mip.height], [32, 16]);
    }
    // The first document was evicted; a new request reopens it.
    let (mip, _) = pools[0].decode(request(16, None), None).unwrap();
    assert_eq!([mip.width, mip.height], [16, 8]);
}
