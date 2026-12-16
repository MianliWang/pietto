//! One authenticated local entry. Only the owner can create entries.
//! Any unavailable lock, stale build, incomplete write or bad tag is a miss.
use hmac::{Hmac, KeyInit, Mac};
use pietto_cli_text::_batch_output::{_new_directory, _write_new};
use rustix::{
    fs::{self, AtFlags, FlockOperation, Mode, OFlags},
    io::Errno,
    process::geteuid,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, Metadata},
    io::Read,
    os::{fd::AsFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
    sync::OnceLock,
};

type Tag = Hmac<Sha256>;
const SECRET: &str = "key.v1";
const PENDING: &str = "pending.v1";
const ENTRY: &str = "batch.v1";
const VERSION: &[u8] = b"pietto-review-batch-v1";
const MAX: usize = 64 * 1024 * 1024;
const RD: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC)
    .union(OFlags::NONBLOCK);

fn private(m: &Metadata) -> bool {
    m.uid() == geteuid().as_raw() && m.mode() & 0o077 == 0
}

fn member(dir: &File, name: &str) -> Option<File> {
    let file = File::from(fs::openat(dir, name, RD, Mode::empty()).ok()?);
    let m = file.metadata().ok()?;
    (private(&m) && m.is_file() && m.nlink() == 1).then_some(file)
}

fn absent(dir: &File, name: &str) -> bool {
    matches!(
        fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW),
        Err(Errno::NOENT)
    )
}

fn read(dir: &File, name: &str, limit: usize) -> Option<Vec<u8>> {
    let f = member(dir, name)?;
    if f.metadata().ok()?.len() > limit as u64 {
        return None;
    }
    let mut content = Vec::new();
    f.take((limit + 1) as u64).read_to_end(&mut content).ok()?;
    (content.len() <= limit).then_some(content)
}

fn compiler() -> Option<&'static [u8; 32]> {
    // Bind the running executable, including the tool, compiler and every
    // dependency. A release string or source revision can cover many builds.
    static ID: OnceLock<Option<[u8; 32]>> = OnceLock::new();
    ID.get_or_init(|| {
        let mut exe = File::open("/proc/self/exe").ok()?;
        let mut h = Sha256::new();
        let mut buf = [0; 65536];
        loop {
            let n = exe.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        Some(h.finalize().into())
    })
    .as_ref()
}

pub(super) struct Slot {
    dir: File,
    path: PathBuf,
    tag: Tag,
}

impl Slot {
    pub(super) fn lock(path: &Path, project: &Path, key: &[u8; 32], create: bool) -> Option<Self> {
        let leaf = path.file_name()?;
        let parent = path.parent()?;
        let parent = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        let root = parent.canonicalize().ok()?;
        if root != std::path::absolute(parent).ok()? {
            return None;
        }
        let path = root.join(leaf);
        if path.starts_with(project) || project.starts_with(&path) {
            return None;
        }
        let parent = File::from(fs::open(&root, RD | OFlags::DIRECTORY, Mode::empty()).ok()?);
        let dir = match fs::openat(&parent, leaf, RD | OFlags::DIRECTORY, Mode::empty()) {
            Ok(d) => File::from(d),
            Err(Errno::NOENT) if create => {
                File::from(_new_directory(parent.as_fd(), Path::new(leaf)).ok()?)
            }
            Err(_) => return None,
        };
        if !private(&dir.metadata().ok()?) {
            return None;
        }
        fs::flock(&dir, FlockOperation::NonBlockingLockExclusive).ok()?;
        if create && absent(&dir, SECRET) {
            // Only initialize an empty directory. Never adopt other contents.
            for item in fs::Dir::read_from(&dir).ok()? {
                if !matches!(item.ok()?.file_name().to_bytes(), b"." | b"..") {
                    return None;
                }
            }
            let mut bytes = VERSION.to_vec();
            bytes.resize(VERSION.len() + 32, 0);
            getrandom::fill(&mut bytes[VERSION.len()..]).ok()?;
            _write_new(dir.as_fd(), Path::new(SECRET), &bytes, &|| Ok(()), false).ok()?;
        }
        let record = read(&dir, SECRET, VERSION.len() + 32)?;
        let secret = record.strip_prefix(VERSION)?;
        if secret.len() != 32 {
            return None;
        }
        let mut tag = Tag::new_from_slice(secret).ok()?;
        tag.update(VERSION);
        tag.update(compiler()?);
        tag.update(key);
        let slot = Self { dir, path, tag };
        slot.current().then_some(slot)
    }

    fn current(&self) -> bool {
        let Ok(m) = self.path.symlink_metadata() else {
            return false;
        };
        let Ok(fd) = self.dir.metadata() else {
            return false;
        };
        m.is_dir() && private(&m) && (m.dev(), m.ino()) == (fd.dev(), fd.ino())
    }

    pub(super) fn hit(&self) -> Option<Vec<u8>> {
        let mut buf = read(&self.dir, ENTRY, MAX + 32)?;
        let n = buf.len().checked_sub(32)?;
        let mut tag = self.tag.clone();
        tag.update(&buf[..n]);
        tag.verify_slice(&buf[n..]).ok()?;
        buf.truncate(n);
        self.current().then_some(buf)
    }

    pub(super) fn store(self, data: &[u8]) -> Option<()> {
        if data.len() > MAX || !self.current() {
            return None;
        }
        let mut tag = self.tag.clone();
        tag.update(data);
        let mut buf = Vec::with_capacity(data.len() + 32);
        buf.extend_from_slice(data);
        buf.extend_from_slice(&tag.finalize().into_bytes());
        // The only temporary name is a reserved slot. A process killed
        // between linking and renaming may leave it behind.
        if !absent(&self.dir, PENDING) {
            member(&self.dir, PENDING)?;
            fs::unlinkat(&self.dir, PENDING, AtFlags::empty()).ok()?;
        }
        if !absent(&self.dir, ENTRY) {
            member(&self.dir, ENTRY)?;
        }
        _write_new(
            self.dir.as_fd(),
            Path::new(PENDING),
            &buf,
            &|| Ok(()),
            false,
        )
        .ok()?;
        if !self.current() {
            return None;
        }
        fs::renameat(&self.dir, PENDING, &self.dir, ENTRY).ok()?;
        fs::fsync(&self.dir).ok()
    }
}
