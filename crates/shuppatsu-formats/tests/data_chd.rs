//! Reads a CHD of the Dreamcast disc (`SHUPPATSU_CHD`) end to end: every hunk decoded and
//! checked against its CRC (all three CD codecs occur), the high-density data track rebuilt as raw 2352-byte sectors and
//! compared with the redump track's hash in `data-manifest/dreamcast.toml`, then its
//! filesystem read and every file compared with the manifest. Skips when `SHUPPATSU_CHD` is
//! unset.

use shuppatsu_formats::chd::{CD_FRAME, Chd};
use shuppatsu_formats::disc::{GD_HIGH_DENSITY_LBA, Iso, ReadAt, Track};
use shuppatsu_formats::sha256::{Sha256, sha256};
use std::collections::BTreeMap;
use std::fs::File;

struct DiskFile(File, u64);

impl ReadAt for DiskFile {
    fn size(&self) -> u64 {
        self.1
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> shuppatsu_formats::Result<()> {
        #[cfg(unix)]
        let r = std::os::unix::fs::FileExt::read_exact_at(&self.0, buf, offset);
        #[cfg(windows)]
        let r = {
            use std::os::windows::fs::FileExt;
            let mut done = 0;
            let mut r = Ok(());
            while done < buf.len() {
                match self.0.seek_read(&mut buf[done..], offset + done as u64) {
                    Ok(0) => {
                        r = Err(std::io::ErrorKind::UnexpectedEof.into());
                        break;
                    }
                    Ok(n) => done += n,
                    Err(e) => {
                        r = Err(e);
                        break;
                    }
                }
            }
            r
        };
        r.map_err(|e| shuppatsu_formats::FormatError::Invalid {
            what: "image file",
            detail: e.to_string(),
        })
    }
}

const MANIFEST: &str = include_str!("../../../data-manifest/dreamcast.toml");

fn manifest_value(key: &str) -> &'static str {
    MANIFEST
        .lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix(" = "))
        .expect("key in the manifest")
        .trim_matches('"')
}

fn hex(h: &[u8; 32]) -> String {
    h.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn chd_of_the_dreamcast_disc() {
    let Some(path) = std::env::var_os("SHUPPATSU_CHD") else {
        eprintln!("SHUPPATSU_CHD unset; skipping");
        return;
    };
    let file = File::open(&path).expect("open the CHD");
    let len = file.metadata().unwrap().len();
    let chd = Chd::open(DiskFile(file, len)).expect("a version 5 CHD");
    let tracks = chd.tracks().to_vec();
    assert!(!tracks.is_empty(), "a CD CHD lists its tracks");

    // Which codec each track's hunks use.
    let hb = u64::from(chd.hunk_bytes());
    for t in &tracks {
        let first = t.start / hb;
        let last = (t.start + u64::from(t.frames) * CD_FRAME as u64).div_ceil(hb);
        let mut counts: BTreeMap<String, u32> = BTreeMap::new();
        for n in first..last {
            let name = chd.hunk_codec(n as u32).map_or("other".into(), |c| {
                String::from_utf8_lossy(&c.to_be_bytes()).into()
            });
            *counts.entry(name).or_default() += 1;
        }
        eprintln!(
            "track {} {} {} frames at {:#x}: {counts:?}",
            t.number, t.kind, t.frames, t.start
        );
    }

    // Every hunk, whatever its codec (the audio track's are mostly FLAC), against its CRC.
    for n in 0..chd.hunk_count() {
        chd.hunk(n).unwrap_or_else(|e| panic!("hunk {n}: {e}"));
    }

    // The high-density data track, rebuilt as the redump's raw sectors.
    let (track, data) = tracks
        .iter()
        .filter(|t| t.is_data() && t.high_density)
        .find_map(|t| {
            Track::detect(&chd, t.start)
                .filter(|d| d.base() == GD_HIGH_DENSITY_LBA)
                .map(|d| (t, d))
        })
        .expect("a GD-ROM high-density data track");
    let mut hasher = Sha256::new();
    let mut frame = vec![0u8; CD_FRAME];
    for i in 0..u64::from(track.frames) {
        chd.read_at(track.start + i * CD_FRAME as u64, &mut frame)
            .unwrap_or_else(|e| panic!("frame {i}: {e}"));
        hasher.update(&frame[..2352]);
    }
    assert_eq!(
        u64::from(track.frames) * 2352,
        manifest_value("track3_size").parse::<u64>().unwrap()
    );
    assert_eq!(hex(&hasher.finish()), manifest_value("track3_sha256"));

    // Its files, as the import reads them.
    let iso = Iso::new(data).expect("ISO 9660 on the track");
    let mut path = None;
    let mut checked = 0;
    for line in MANIFEST.lines() {
        if let Some(p) = line.strip_prefix("path = \"") {
            path = p.strip_suffix('"').map(str::to_owned);
        } else if let Some(h) = line.strip_prefix("sha256 = \"")
            && let Some(p) = path.take()
        {
            let e = iso
                .find(&p)
                .unwrap()
                .unwrap_or_else(|| panic!("{p} on the disc"));
            assert_eq!(
                hex(&sha256(&iso.read(&e).unwrap())),
                h.trim_end_matches('"'),
                "{p}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 130);
}
