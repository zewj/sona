//! Covers from real files. Rune can be built without its image decoders, which would hide them.

use rune::ImageCache;
use sona_ui::state::Covers;
use std::path::Path;
use std::time::{Duration, Instant};

#[test]
fn every_format_the_sites_use_is_drawn() {
    for name in ["sample.jpg", "sample.png", "sample.webp"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/covers")
            .join(name);
        let images = ImageCache::new(std::sync::Arc::new(|| {}));
        let image = images.file_scaled(&path, 48.0, 2.0);
        let start = Instant::now();
        while !image.is_ready() && image.error().is_none() {
            assert!(start.elapsed() < Duration::from_secs(10), "{name}");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(image.error().is_none(), "{name}: {:?}", image.error());
        let covers = Covers {
            images: Some(images),
            saved: [("url".to_owned(), path)].into(),
            samples: Default::default(),
        };
        assert!(covers.get("url").is_some(), "{name}");
    }
}
