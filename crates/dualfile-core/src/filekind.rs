//! File type classification with bounded local header reads.
use std::{io::Read, path::Path, time::Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileKind {
    Image,
    Video,
    Audio,
    Document,
    Archive,
    Code,
    Font,
    Model3d,
    Data,
    Program,
    Other,
}
impl FileKind {
    pub const ALL: [Self; 11] = [
        Self::Image,
        Self::Video,
        Self::Audio,
        Self::Document,
        Self::Archive,
        Self::Code,
        Self::Font,
        Self::Model3d,
        Self::Data,
        Self::Program,
        Self::Other,
    ];
    pub const fn id(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Document => "document",
            Self::Archive => "archive",
            Self::Code => "code",
            Self::Font => "font",
            Self::Model3d => "model3d",
            Self::Data => "data",
            Self::Program => "program",
            Self::Other => "other",
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }
}
use FileKind::*;

const EXTENSIONS: &[(FileKind, &[&str])] = &[
    (
        Image,
        &[
            "jpg", "jpeg", "png", "gif", "webp", "svg", "heic", "heif", "avif", "bmp", "tif",
            "tiff", "ico", "raw", "cr2", "cr3", "nef", "arw", "dng", "orf", "rw2", "jxl", "svgz",
            "crw", "nrw", "raf", "pef", "psd", "xcf", "jfif",
        ],
    ),
    (
        Video,
        &[
            "mp4", "mkv", "webm", "mov", "avi", "m4v", "mpeg", "mpg", "wmv", "flv", "ogv", "3gp",
            "3g2", "mts", "m2ts", "vob", "divx",
        ],
    ),
    (
        Audio,
        &[
            "mp3", "flac", "ogg", "opus", "wav", "aac", "m4a", "wma", "aiff", "wv", "ape", "mid",
            "midi", "mka", "oga", "amr",
        ],
    ),
    (
        Document,
        &[
            "pdf", "doc", "docx", "odt", "txt", "md", "xls", "xlsx", "ods", "ppt", "pptx", "odp",
            "rtf", "csv", "epub", "docm", "xlsm", "pptm", "odg", "mobi", "azw3", "fb2", "djvu",
            "ps", "xps", "pages", "numbers", "key",
        ],
    ),
    (
        Archive,
        &[
            "zip", "7z", "tar", "gz", "bz2", "xz", "rar", "zst", "tgz", "lz", "lzma", "lz4", "cab",
            "iso", "cpio",
        ],
    ),
    (
        Code,
        &[
            "rs", "ts", "tsx", "js", "jsx", "py", "c", "h", "cpp", "hpp", "cs", "go", "java", "rb",
            "php", "json", "toml", "yaml", "yml", "html", "htm", "css", "scss", "sh", "bash",
            "sql", "xml", "vue", "svelte", "kt", "swift", "lua", "pl", "dart", "scala", "ex",
            "exs", "erl", "hs", "clj", "zig", "asm", "bat", "cmd", "ps1", "fish", "zsh", "ini",
            "cfg", "conf", "mjs", "cjs", "jsonc", "less", "sass", "proto", "graphql", "tf",
            "ipynb",
        ],
    ),
    (Font, &["ttf", "otf", "woff", "woff2", "ttc", "eot", "pfb"]),
    (
        Model3d,
        &[
            "stl", "3mf", "step", "stp", "iges", "igs", "obj", "fbx", "gltf", "glb", "ply", "dae",
            "blend", "3ds", "x3d", "amf", "scad", "dwg", "dxf", "skp", "f3d", "sldprt", "sldasm",
            "ifc", "3dm", "usdz",
        ],
    ),
    (
        Data,
        &[
            "db", "sqlite", "sqlite3", "db3", "mdb", "accdb", "parquet", "avro", "feather",
            "arrow", "h5", "hdf5", "npy", "npz", "pkl", "pickle", "dat", "bin",
        ],
    ),
    (
        Program,
        &[
            "exe", "msi", "dll", "so", "dylib", "apk", "aab", "ipa", "deb", "rpm", "appimage",
            "dmg", "pkg", "jar", "war", "snap",
        ],
    ),
];
fn extension(name: &str) -> &str {
    name.rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map_or("", |(_, ext)| ext)
}
pub fn kind_by_extension(name: &str) -> Option<FileKind> {
    let ext = extension(name);
    EXTENSIONS.iter().find_map(|(kind, exts)| {
        exts.iter()
            .any(|e| e.eq_ignore_ascii_case(ext))
            .then_some(*kind)
    })
}
pub const AMBIGUOUS_EXTENSIONS: [&str; 1] = ["ts"];
pub fn is_ambiguous(name: &str) -> bool {
    AMBIGUOUS_EXTENSIONS
        .iter()
        .any(|e| e.eq_ignore_ascii_case(extension(name)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Classified {
    pub kind: FileKind,
    pub by_content: bool,
}
#[derive(Clone, Copy)]
pub struct Signature {
    pub kind: FileKind,
    pub keep: &'static [FileKind],
    pub scope: Scope,
}
#[derive(Clone, Copy)]
pub enum Scope {
    Any,
    ExtsOrUnknown(&'static [&'static str]),
}
use Scope::*;
pub const HEAD_BYTES: usize = 512;

fn at(head: &[u8], offset: usize, bytes: &[u8]) -> bool {
    head.get(offset..offset + bytes.len()) == Some(bytes)
}
fn transport(head: &[u8], start: usize, stride: usize) -> bool {
    (0..3).all(|i| {
        let offset = start + i * stride;
        head.get(offset..offset + 4).is_some_and(|p| {
            p[0] == 0x47 && p[1] & 0x80 == 0 && p[3] & 0x30 != 0 && p[3] & 0xc0 != 0x40
        })
    })
}
type SignatureCheck = (Signature, fn(&[u8]) -> bool);
const SIGNATURES: &[SignatureCheck] = &[
    (
        Signature {
            kind: Image,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\x89PNG\x0d\x0a\x1a\x0a"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\xff\xd8\xff"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"GIF87a"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"GIF89a"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"II*\x00"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"MM\x00*"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"8BPS"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"RIFF") && at(h, 8, b"WEBP"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[],
            scope: Any,
        },
        |h| {
            at(h, 0, b"BM")
                && at(h, 6, &[0; 4])
                && h.get(14..18).is_some_and(|b| {
                    matches!(
                        u32::from_le_bytes(b.try_into().unwrap()),
                        12 | 40 | 52 | 56 | 64 | 108 | 124
                    )
                })
        },
    ),
    (
        Signature {
            kind: Image,
            keep: &[],
            scope: ExtsOrUnknown(&["ico", "cur"]),
        },
        |h| at(h, 0, b"\x00\x00\x01\x00"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[],
            scope: ExtsOrUnknown(&["ico", "cur"]),
        },
        |h| at(h, 0, b"\x00\x00\x02\x00"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[],
            scope: ExtsOrUnknown(&["jxl"]),
        },
        |h| at(h, 0, b"\xff\x0a"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\x00\x00\x00\x0cJXL \x0d\x0a\x87\x0a"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[Image],
            scope: Any,
        },
        |h| at(h, 4, b"ftyp") && at(h, 8, b"heic"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[Image],
            scope: Any,
        },
        |h| at(h, 4, b"ftyp") && at(h, 8, b"heix"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[Image],
            scope: Any,
        },
        |h| at(h, 4, b"ftyp") && at(h, 8, b"hevc"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[Image],
            scope: Any,
        },
        |h| at(h, 4, b"ftyp") && at(h, 8, b"hevx"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[Image],
            scope: Any,
        },
        |h| at(h, 4, b"ftyp") && at(h, 8, b"mif1"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[Image],
            scope: Any,
        },
        |h| at(h, 4, b"ftyp") && at(h, 8, b"msf1"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[Image],
            scope: Any,
        },
        |h| at(h, 4, b"ftyp") && at(h, 8, b"avif"),
    ),
    (
        Signature {
            kind: Image,
            keep: &[Image],
            scope: Any,
        },
        |h| at(h, 4, b"ftyp") && at(h, 8, b"avis"),
    ),
    (
        Signature {
            kind: Audio,
            keep: &[Audio, Video],
            scope: Any,
        },
        |h| at(h, 4, b"ftyp") && at(h, 8, b"M4A "),
    ),
    (
        Signature {
            kind: Audio,
            keep: &[Audio, Video],
            scope: Any,
        },
        |h| at(h, 4, b"ftyp") && at(h, 8, b"M4B "),
    ),
    (
        Signature {
            kind: Audio,
            keep: &[Audio, Video],
            scope: Any,
        },
        |h| at(h, 4, b"ftyp") && at(h, 8, b"M4P "),
    ),
    (
        Signature {
            kind: Audio,
            keep: &[Audio, Video],
            scope: Any,
        },
        |h| at(h, 4, b"ftyp") && at(h, 8, b"F4A "),
    ),
    (
        Signature {
            kind: Video,
            keep: &[Audio, Image],
            scope: Any,
        },
        |h| at(h, 4, b"ftyp") && h.len() >= 12,
    ),
    (
        Signature {
            kind: Video,
            keep: &[Audio],
            scope: Any,
        },
        |h| at(h, 0, b"\x1aE\xdf\xa3"),
    ),
    (
        Signature {
            kind: Video,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"RIFF") && at(h, 8, b"AVI "),
    ),
    (
        Signature {
            kind: Video,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\x00\x00\x01\xba"),
    ),
    (
        Signature {
            kind: Video,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"FLV\x01"),
    ),
    (
        Signature {
            kind: Video,
            keep: &[Audio],
            scope: Any,
        },
        |h| at(h, 0, b"0&\xb2u\x8ef\xcf\x11"),
    ),
    (
        Signature {
            kind: Audio,
            keep: &[Video, Audio],
            scope: Any,
        },
        |h| at(h, 0, b"OggS"),
    ),
    (
        Signature {
            kind: Video,
            keep: &[],
            scope: ExtsOrUnknown(&["ts", "m2ts", "mts", "tp", "trp", "m2t"]),
        },
        |h| transport(h, 0, 188),
    ),
    (
        Signature {
            kind: Video,
            keep: &[],
            scope: ExtsOrUnknown(&["ts", "m2ts", "mts", "tp", "trp", "m2t"]),
        },
        |h| transport(h, 4, 192),
    ),
    (
        Signature {
            kind: Audio,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"ID3"),
    ),
    (
        Signature {
            kind: Audio,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"fLaC"),
    ),
    (
        Signature {
            kind: Audio,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"MThd"),
    ),
    (
        Signature {
            kind: Audio,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"MAC "),
    ),
    (
        Signature {
            kind: Audio,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"wvpk"),
    ),
    (
        Signature {
            kind: Audio,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"RIFF") && at(h, 8, b"WAVE"),
    ),
    (
        Signature {
            kind: Audio,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"FORM") && at(h, 8, b"AIFF"),
    ),
    (
        Signature {
            kind: Audio,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"FORM") && at(h, 8, b"AIFC"),
    ),
    (
        Signature {
            kind: Archive,
            keep: &[Document, Program, Model3d, Data, Image],
            scope: Any,
        },
        |h| at(h, 0, b"PK\x03\x04"),
    ),
    (
        Signature {
            kind: Archive,
            keep: &[Document, Program, Model3d, Data, Image],
            scope: Any,
        },
        |h| at(h, 0, b"PK\x05\x06"),
    ),
    (
        Signature {
            kind: Archive,
            keep: &[Document, Program, Model3d, Data, Image],
            scope: Any,
        },
        |h| at(h, 0, b"PK\x07\x08"),
    ),
    (
        Signature {
            kind: Archive,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"7z\xbc\xaf'\x1c"),
    ),
    (
        Signature {
            kind: Archive,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"Rar!\x1a\x07"),
    ),
    (
        Signature {
            kind: Archive,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"BZh"),
    ),
    (
        Signature {
            kind: Archive,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\xfd7zXZ\x00"),
    ),
    (
        Signature {
            kind: Archive,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"(\xb5/\xfd"),
    ),
    (
        Signature {
            kind: Archive,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\x04\x22M\x18"),
    ),
    (
        Signature {
            kind: Archive,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"MSCF"),
    ),
    (
        Signature {
            kind: Archive,
            keep: &[Image],
            scope: Any,
        },
        |h| at(h, 0, b"\x1f\x8b"),
    ),
    (
        Signature {
            kind: Archive,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 257, b"ustar"),
    ),
    (
        Signature {
            kind: Archive,
            keep: &[Program],
            scope: Any,
        },
        |h| at(h, 0, b"!<arch>\x0a"),
    ),
    (
        Signature {
            kind: Document,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"%PDF-"),
    ),
    (
        Signature {
            kind: Document,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"{\x5crtf"),
    ),
    (
        Signature {
            kind: Document,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"%!PS"),
    ),
    (
        Signature {
            kind: Document,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"AT&TFORM"),
    ),
    (
        Signature {
            kind: Document,
            keep: &[Program, Data],
            scope: Any,
        },
        |h| at(h, 0, b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"),
    ),
    (
        Signature {
            kind: Data,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\x00\x01\x00\x00Standard Jet DB"),
    ),
    (
        Signature {
            kind: Font,
            keep: &[],
            scope: Any,
        },
        |h| {
            at(h, 0, &[0, 1, 0, 0])
                && h.get(4..6)
                    .is_some_and(|b| (1..=64).contains(&u16::from_be_bytes([b[0], b[1]])))
        },
    ),
    (
        Signature {
            kind: Font,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"true"),
    ),
    (
        Signature {
            kind: Font,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"OTTO"),
    ),
    (
        Signature {
            kind: Font,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"ttcf"),
    ),
    (
        Signature {
            kind: Font,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"wOFF"),
    ),
    (
        Signature {
            kind: Font,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"wOF2"),
    ),
    (
        Signature {
            kind: Data,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"SQLite format 3\x00"),
    ),
    (
        Signature {
            kind: Data,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"PAR1"),
    ),
    (
        Signature {
            kind: Data,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\x89HDF\x0d\x0a\x1a\x0a"),
    ),
    (
        Signature {
            kind: Data,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\x93NUMPY"),
    ),
    (
        Signature {
            kind: Data,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"Obj\x01"),
    ),
    (
        Signature {
            kind: Data,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"ARROW1"),
    ),
    (
        Signature {
            kind: Model3d,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"ISO-10303-21;"),
    ),
    (
        Signature {
            kind: Model3d,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"glTF"),
    ),
    (
        Signature {
            kind: Model3d,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"Kaydara FBX Binary  \x00"),
    ),
    (
        Signature {
            kind: Model3d,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"ply\x0a"),
    ),
    (
        Signature {
            kind: Model3d,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"ply\x0d\x0a"),
    ),
    (
        Signature {
            kind: Model3d,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"BLENDER"),
    ),
    (
        Signature {
            kind: Model3d,
            keep: &[],
            scope: Any,
        },
        |h| h.starts_with(b"solid") && h.windows(5).any(|w| w == b"facet"),
    ),
    (
        Signature {
            kind: Model3d,
            keep: &[],
            scope: Any,
        },
        |h| {
            h.starts_with(b"AC10")
                && h.get(4..6)
                    .is_some_and(|b| b.iter().all(u8::is_ascii_digit))
        },
    ),
    (
        Signature {
            kind: Program,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\x7fELF"),
    ),
    (
        Signature {
            kind: Program,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\xed\xab\xee\xdb"),
    ),
    (
        Signature {
            kind: Program,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\xfe\xed\xfa\xce"),
    ),
    (
        Signature {
            kind: Program,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\xfe\xed\xfa\xcf"),
    ),
    (
        Signature {
            kind: Program,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\xce\xfa\xed\xfe"),
    ),
    (
        Signature {
            kind: Program,
            keep: &[],
            scope: Any,
        },
        |h| at(h, 0, b"\xcf\xfa\xed\xfe"),
    ),
    (
        Signature {
            kind: Program,
            keep: &[],
            scope: Any,
        },
        |h| {
            h.starts_with(b"MZ")
                && h.get(60..64).is_some_and(|b| {
                    (64..=4096).contains(&u32::from_le_bytes(b.try_into().unwrap()))
                })
        },
    ),
    (
        Signature {
            kind: Code,
            keep: &[],
            scope: ExtsOrUnknown(&[]),
        },
        |h| at(h, 0, b"#!"),
    ),
    (
        Signature {
            kind: Code,
            keep: &[],
            scope: ExtsOrUnknown(&[]),
        },
        |h| at(h, 0, b"<?php"),
    ),
];
pub fn sniff(head: &[u8]) -> Option<Signature> {
    let head = &head[..head.len().min(HEAD_BYTES)];
    SIGNATURES
        .iter()
        .find_map(|(sig, check)| check(head).then_some(*sig))
}

/// Explicit single-file check. An unknown signature must never inherit the suffix.
pub fn check_content(
    vfs: &dyn crate::vfs::Vfs,
    path: &crate::vfs::VPath,
    cancelled: impl Fn() -> bool,
) -> crate::Result<Option<FileKind>> {
    let checkpoint = || {
        if cancelled() {
            Err(crate::Error::Cancelled)
        } else {
            Ok(())
        }
    };
    checkpoint()?;
    vfs.stat_file(path)?;
    checkpoint()?;
    let head = vfs.read_range(path, 0, HEAD_BYTES)?;
    checkpoint()?;
    Ok(sniff(&head).map(|signature| signature.kind))
}

pub fn classify(name: &str, head: Option<&[u8]>) -> Classified {
    let ext = kind_by_extension(name);
    let fallback = Classified {
        kind: ext.unwrap_or(Other),
        by_content: false,
    };
    let Some(sig) = head.and_then(sniff) else {
        return fallback;
    };
    if ext.is_some()
        && matches!(sig.scope, ExtsOrUnknown(allowed) if !allowed.iter().any(|e| e.eq_ignore_ascii_case(extension(name))))
    {
        return fallback;
    }
    if ext != Some(sig.kind) && ext.is_some_and(|kind| sig.keep.contains(&kind)) {
        return fallback;
    }
    Classified {
        kind: sig.kind,
        by_content: true,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Location {
    Local,
    Network,
    Unknown,
}

struct Mount {
    id: u64,
    point: std::path::PathBuf,
    location: Location,
}

pub struct MountTable(Vec<Mount>);

impl MountTable {
    pub fn read(path: &Path) -> Option<Self> {
        const LIMIT: u64 = 4 * 1024 * 1024;
        let mut table = String::new();
        std::fs::File::open(path)
            .ok()?
            .take(LIMIT + 1)
            .read_to_string(&mut table)
            .ok()?;
        if table.len() as u64 > LIMIT {
            return None;
        }
        Self::parse(&table)
    }

    pub fn current() -> Option<Self> {
        Self::read(Path::new("/proc/self/mountinfo"))
    }

    pub fn parse(table: &str) -> Option<Self> {
        if !table.ends_with('\n') {
            return None;
        }
        let mut mounts = Vec::new();
        let mut ids = std::collections::HashSet::new();
        for line in table.lines() {
            let (left, right) = line.split_once(" - ")?;
            let fields: Vec<_> = left.split_ascii_whitespace().collect();
            let [id, parent, dev, root, point, options, ..] = fields.as_slice() else {
                return None;
            };
            let id = id.parse().ok()?;
            parent.parse::<u64>().ok()?;
            let (major, minor) = dev.split_once(':')?;
            major.parse::<u32>().ok()?;
            minor.parse::<u32>().ok()?;
            if !matches!(options.split(',').next(), Some("ro" | "rw")) || !ids.insert(id) {
                return None;
            }
            let point = std::path::PathBuf::from(crate::drives::unescape(point));
            if !point.is_absolute() {
                return None;
            }
            let mut fields = right.split_ascii_whitespace();
            let fs = fields.next()?;
            // Bind-mounted Linux namespaces use roots such as net:[4026531840].
            if !root.starts_with('/')
                && !(fs == "nsfs" && root.contains(":[") && root.ends_with(']'))
            {
                return None;
            }
            fields.next()?;
            fields.next()?;
            if fields.next().is_some() {
                return None;
            }
            let location = if crate::drives::local_space_type(fs) {
                Location::Local
            } else if crate::drives::network_mount_type(fs) {
                Location::Network
            } else {
                Location::Unknown
            };
            mounts.push(Mount {
                id,
                point,
                location,
            });
        }
        (!mounts.is_empty()).then_some(Self(mounts))
    }

    fn matching(&self, path: &Path) -> Option<&Mount> {
        if !path.is_absolute()
            || path
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        {
            return None;
        }
        self.0
            .iter()
            .filter(|mount| path.starts_with(&mount.point))
            .max_by_key(|mount| mount.point.components().count())
    }

    pub(crate) fn local_mount_id(&self, path: &Path) -> Option<u64> {
        let mount = self.matching(path)?;
        (mount.location == Location::Local).then_some(mount.id)
    }

    pub fn location(&self, path: &Path) -> Location {
        let Some(mount) = self.matching(path) else {
            return Location::Unknown;
        };
        // A deeper local mount does not make traversal through a network mount safe.
        if self
            .0
            .iter()
            .any(|m| path.starts_with(&m.point) && m.location == Location::Network)
        {
            return Location::Network;
        }
        if self
            .0
            .iter()
            .any(|m| path.starts_with(&m.point) && m.location == Location::Unknown)
        {
            return Location::Unknown;
        }
        mount.location
    }
}

pub fn local_for_content(path: &crate::vfs::VPath, table: Option<&MountTable>) -> bool {
    path.outer().is_none()
        && path.scheme() == crate::vfs::Scheme::Local
        && table.is_some_and(|table| table.location(path.path()) == Location::Local)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContentRead {
    Matched(FileKind),
    NoSignature,
    Unreadable,
    NotRegular,
    Skipped(Location),
    Budget,
}

#[cfg(target_os = "linux")]
fn same_device(parent_device: u64, file_device: u64) -> bool {
    parent_device == file_device
}

#[cfg(target_os = "linux")]
fn read_local(path: &Path, table: &MountTable, deadline: Instant) -> Result<Vec<u8>, ContentRead> {
    use rustix::fs::{self, AtFlags, FileType, Mode, OFlags, ResolveFlags, StatxFlags};
    use std::os::fd::AsRawFd;
    let unreadable = |_| ContentRead::Unreadable;
    let unknown = ContentRead::Skipped(Location::Unknown);
    let time = || {
        if Instant::now() < deadline {
            Ok(())
        } else {
            Err(ContentRead::Budget)
        }
    };
    time()?;
    let parent_path = path.parent().ok_or(unknown)?;
    let parent_mount = table.matching(parent_path).ok_or(unknown)?;
    let mount = table.matching(path).ok_or(unknown)?;
    if table.location(parent_path) != Location::Local || parent_mount.id != mount.id {
        return Err(unknown);
    }
    let parent = fs::openat2(
        fs::CWD,
        parent_path,
        OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )
    .map_err(unreadable)?;
    let mount_matches = |fd: &rustix::fd::OwnedFd, expected| {
        fs::statx(
            fd,
            "",
            AtFlags::EMPTY_PATH | AtFlags::STATX_DONT_SYNC,
            StatxFlags::MNT_ID,
        )
        .is_ok_and(|s| s.stx_mask & StatxFlags::MNT_ID.bits() != 0 && s.stx_mnt_id == expected)
    };
    if !mount_matches(&parent, parent_mount.id) {
        return Err(unknown);
    }
    time()?;
    let handle = fs::openat2(
        &parent,
        path.file_name().ok_or(unknown)?,
        OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_XDEV | ResolveFlags::NO_SYMLINKS,
    )
    .map_err(unreadable)?;
    let original = fs::fstat(&handle).map_err(unreadable)?;
    if FileType::from_raw_mode(original.st_mode) != FileType::RegularFile {
        return Err(ContentRead::NotRegular);
    }
    if !mount_matches(&handle, mount.id)
        || !same_device(
            fs::fstat(&parent).map_err(unreadable)?.st_dev,
            original.st_dev,
        )
    {
        return Err(unknown);
    }
    time()?;
    let fd = fs::open(
        format!("/proc/self/fd/{}", handle.as_raw_fd()),
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(unreadable)?;
    let opened = fs::fstat(&fd).map_err(unreadable)?;
    if original.st_dev != opened.st_dev || original.st_ino != opened.st_ino {
        return Err(unknown);
    }
    let mut file = std::fs::File::from(fd);
    let mut head = vec![0; HEAD_BYTES];
    let mut read = 0;
    while read < head.len() {
        time()?;
        match file.read(&mut head[read..]) {
            Ok(0) => break,
            Ok(n) => read += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(ContentRead::Unreadable),
        }
    }
    time()?;
    head.truncate(read);
    Ok(head)
}

fn read_with_table(
    path: &Path,
    table: Option<&MountTable>,
    deadline: Instant,
) -> Result<Vec<u8>, ContentRead> {
    if Instant::now() >= deadline {
        return Err(ContentRead::Budget);
    }
    if let Some(table) = table {
        let location = table.location(path);
        if location != Location::Local {
            return Err(ContentRead::Skipped(location));
        }
        #[cfg(target_os = "linux")]
        return read_local(path, table, deadline);
    }
    Err(ContentRead::Skipped(Location::Unknown))
}

pub fn read_head(path: &Path, deadline: Instant) -> Option<Vec<u8>> {
    if Instant::now() >= deadline {
        return None;
    }
    read_with_table(path, MountTable::current().as_ref(), deadline).ok()
}

pub fn classify_path_with_table(
    path: &Path,
    table: Option<&MountTable>,
    deadline: Instant,
) -> (Classified, ContentRead) {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    match read_with_table(path, table, deadline) {
        Ok(head) => {
            let classified = classify(name, Some(&head));
            let status = if classified.by_content {
                ContentRead::Matched(classified.kind)
            } else {
                ContentRead::NoSignature
            };
            (classified, status)
        }
        Err(status) => (classify(name, None), status),
    }
}

pub fn classify_path(path: &Path, deadline: Instant) -> Classified {
    classify_path_with_table(path, MountTable::current().as_ref(), deadline).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::{fs, time::Duration};

    const FIXTURE: &str = include_str!("../../../tests/fixtures/file-kinds.json");

    fn decode(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn extension_table_is_unique_and_keeps_old_assignments() {
        let mut seen = std::collections::HashSet::new();
        assert!(EXTENSIONS
            .iter()
            .all(|(_, exts)| exts.iter().all(|ext| seen.insert(ext))));
        for (kind, old) in [
            (Image, "jpg jpeg png gif webp svg heic heif avif bmp tif tiff ico raw cr2 cr3 nef arw dng orf rw2"),
            (Audio, "mp3 flac ogg opus wav aac m4a wma aiff"),
            (Video, "mp4 mkv webm mov avi m4v mpeg mpg wmv"),
            (Document, "pdf doc docx odt txt md xls xlsx ods ppt pptx odp rtf csv epub"),
            (Archive, "zip 7z tar gz bz2 xz rar zst tgz"),
            (Code, "rs ts tsx js jsx py c h cpp hpp cs go java rb php json toml yaml yml html htm css scss sh bash sql xml vue svelte"),
        ] {
            for ext in old.split_whitespace() {
                assert_eq!(kind_by_extension(&format!("x.{ext}")), Some(kind));
            }
        }
        for kind in FileKind::ALL {
            assert_eq!(FileKind::from_id(kind.id()), Some(kind));
        }
    }

    #[test]
    fn extension_table_matches_fixture() {
        let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
        let actual: std::collections::BTreeMap<_, _> = EXTENSIONS
            .iter()
            .map(|(kind, exts)| (kind.id(), *exts))
            .collect();
        assert_eq!(serde_json::to_value(actual).unwrap(), fixture["extensions"]);
    }

    #[test]
    fn classify_cases_from_fixture() {
        let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let head = case["head"].as_str().map(decode);
            let result = classify(case["name"].as_str().unwrap(), head.as_deref());
            assert_eq!(
                result.kind.id(),
                case["kind"].as_str().unwrap(),
                "{}",
                case["id"]
            );
            assert_eq!(
                result.by_content,
                case["byContent"].as_bool().unwrap(),
                "{}",
                case["id"]
            );
        }
        for case in fixture["extensionOnly"].as_array().unwrap() {
            assert_eq!(
                classify(case["name"].as_str().unwrap(), None).kind.id(),
                case["kind"].as_str().unwrap()
            );
        }
    }

    #[test]
    fn mpeg_ts_needs_three_sync_bytes_and_scope() {
        for (start, stride, name, size) in [(0, 188, "x.ts", 380), (4, 192, "x.m2ts", 392)] {
            let mut head = vec![0; size];
            for index in 0..3 {
                let position = start + stride * index;
                head[position..position + 4].copy_from_slice(&[0x47, 0, 0, 0x10]);
            }
            assert!(!classify(name, Some(&head[..size - 1])).by_content);
            assert_eq!(
                classify(name, Some(&head)),
                Classified {
                    kind: Video,
                    by_content: true
                }
            );
            assert_eq!(classify("x.txt", Some(&head)).kind, Document);
            head[size - 1] = 0x50;
            assert!(!classify(name, Some(&head)).by_content);
        }
        assert_eq!(classify("x.ts", Some(b"import a")).kind, Code);
        assert_eq!(classify("x.ts", Some(b"G")).kind, Code);
    }

    #[test]
    fn sniff_never_panics_and_needs_exact_bytes() {
        let mut seed = 208u32;
        let head: Vec<_> = (0..512)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 24) as u8
            })
            .collect();
        for size in [0, 1, 3, 11, 187, 188, 376, 377, 511, 512] {
            assert!(sniff(&head[..size]).is_none());
        }
        let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            if case["id"].as_str().unwrap().starts_with("broken-") {
                assert!(
                    sniff(&decode(case["head"].as_str().unwrap())).is_none(),
                    "{}",
                    case["id"]
                );
            }
        }
    }

    #[test]
    fn mount_table_requires_complete_local_match() {
        let root = "11 1 0:1 / / rw - ext4 /dev/x rw\n";
        let network = "12 11 0:2 / /work/net rw - nfs server:/ rw\n";
        let single = "13 11 0:2 /file /work/single.ts rw - nfs server:/ rw\n";
        let no_match = MountTable::parse(network).unwrap();
        let nonexistent = tempfile::tempdir().unwrap().path().join("mountinfo");
        assert!(MountTable::read(&nonexistent).is_none());
        for malformed in [
            "",
            "11 1 0:1 / / rw - ext4 /dev/x rw",
            "11 1 z / / rw - ext4 /dev/x rw\n",
            "truncated\n",
        ] {
            assert!(MountTable::parse(malformed).is_none());
        }
        assert_eq!(
            no_match.location(Path::new("/work/a.ts")),
            Location::Unknown
        );
        let table = MountTable::parse(&format!("{root}{network}{single}")).unwrap();
        for path in ["/work/net", "/work/net/sub/a.ts", "/work/single.ts"] {
            assert_eq!(table.location(Path::new(path)), Location::Network);
            assert_eq!(
                read_with_table(
                    Path::new(path),
                    Some(&table),
                    Instant::now() + Duration::from_secs(2)
                ),
                Err(ContentRead::Skipped(Location::Network))
            );
        }
        assert_eq!(table.location(Path::new("/work/a.ts")), Location::Local);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn file_mount_boundaries_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bind.ts");
        fs::write(&path, b"private").unwrap();
        let table = MountTable::parse(&format!(
            "10 1 0:1 / / rw - ext4 /dev/x rw\n11 10 0:2 /file {} rw - ext4 /dev/y rw\n",
            path.display()
        ))
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        assert_eq!(
            read_with_table(&path, Some(&table), deadline),
            Err(ContentRead::Skipped(Location::Unknown))
        );
        // Simulate the fstat device IDs of a parent and a separately bound file.
        assert!(!same_device(1, 2));
        assert!(same_device(1, 1));
    }

    #[test]
    fn explicit_check_uses_only_the_first_512_bytes() {
        use crate::vfs::{LocalVfs, VPath};
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("wrong.jpg");
        let path = VPath::local(&file).unwrap();
        let check = |bytes: &[u8]| {
            std::fs::write(&file, bytes).unwrap();
            check_content(&LocalVfs, &path, || false).unwrap()
        };
        assert_eq!(check(b""), None);
        assert_eq!(check(b"%PDF-1.7"), Some(Document));
        let mut bytes = vec![b' '; 512];
        bytes[..5].copy_from_slice(b"solid");
        bytes[507..].copy_from_slice(b"facet");
        assert_eq!(check(&bytes), Some(Model3d));
        bytes.insert(5, b' ');
        assert_eq!(check(&bytes), None);
        assert!(matches!(
            check_content(&LocalVfs, &path, || true),
            Err(crate::Error::Cancelled)
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn read_head_is_bounded_and_safe() {
        use std::{
            ffi::CString,
            os::unix::{
                ffi::OsStrExt,
                fs::{symlink, PermissionsExt},
            },
        };
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        let empty = dir.path().join("empty");
        let link = dir.path().join("link");
        let fifo = dir.path().join("fifo");
        fs::write(&file, vec![65; 10 << 20]).unwrap();
        fs::write(&empty, []).unwrap();
        symlink(&file, &link).unwrap();
        let fifo_name = CString::new(fifo.as_os_str().as_bytes()).unwrap();
        // SAFETY: the name is a valid C string naming a new path in the temporary directory.
        assert_eq!(unsafe { libc::mkfifo(fifo_name.as_ptr(), 0o600) }, 0);
        let deadline = Instant::now() + Duration::from_secs(2);
        assert_eq!(read_head(&file, deadline).unwrap(), vec![65; 512]);
        assert!(read_head(&empty, deadline).unwrap().is_empty());
        assert!(read_head(&link, deadline).is_none());
        assert!(read_head(&fifo, deadline).is_none());
        assert!(Instant::now() < deadline);
        assert!(read_head(dir.path(), deadline).is_none());
        assert!(read_head(&file, Instant::now()).is_none());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        if rustix::process::geteuid().as_raw() != 0 {
            assert!(read_head(&file, deadline).is_none());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn replacement_before_acquiring_descriptor_is_not_read() {
        use std::{
            ffi::CString,
            os::unix::{ffi::OsStrExt, fs::symlink},
        };
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("entry");
        let other = dir.path().join("other");
        fs::write(&entry, b"text").unwrap();
        fs::write(&other, b"private").unwrap();
        let mount = MountTable::current().unwrap();
        assert!(fs::symlink_metadata(&entry).unwrap().is_file());
        fs::remove_file(&entry).unwrap();
        symlink(&other, &entry).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        assert_eq!(
            read_with_table(&entry, Some(&mount), deadline),
            Err(ContentRead::NotRegular)
        );
        fs::remove_file(&entry).unwrap();
        fs::write(&entry, b"text").unwrap();
        assert!(fs::symlink_metadata(&entry).unwrap().is_file());
        fs::remove_file(&entry).unwrap();
        let fifo = CString::new(entry.as_os_str().as_bytes()).unwrap();
        // SAFETY: the name is a valid C string naming a new path in the temporary directory.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        assert_eq!(
            read_with_table(&entry, Some(&mount), deadline),
            Err(ContentRead::NotRegular)
        );
        assert!(Instant::now() < deadline);
    }
}
