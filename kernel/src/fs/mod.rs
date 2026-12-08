pub mod devfs;
pub mod fd;
pub mod integrity;
pub mod procfs;
pub mod ramfs;
pub mod vault_fs;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ptr::addr_of_mut;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Dir,
    File,
    Device,
    Dynamic,
    Vault,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Dir => "dir",
            Kind::File => "file",
            Kind::Device => "dev",
            Kind::Dynamic => "proc",
            Kind::Vault => "vault",
        }
    }
}

pub struct Node {
    pub name: String,
    pub kind: Kind,
    pub tag: &'static str,
    pub data: Vec<u8>,
    pub children: Vec<Node>,
    pub pinned: bool,
    pub readonly: bool,
}

impl Node {
    fn base(name: &str, kind: Kind, tag: &'static str) -> Self {
        Node {
            name: name.to_string(),
            kind,
            tag,
            data: Vec::new(),
            children: Vec::new(),
            pinned: false,
            readonly: false,
        }
    }

    pub fn dir(name: &str) -> Self {
        Self::base(name, Kind::Dir, "")
    }

    pub fn file(name: &str, body: &[u8]) -> Self {
        let mut n = Self::base(name, Kind::File, "");
        n.data = body.to_vec();
        n
    }

    pub fn device(name: &str, tag: &'static str) -> Self {
        Self::base(name, Kind::Device, tag)
    }

    pub fn dynamic(name: &str, tag: &'static str) -> Self {
        Self::base(name, Kind::Dynamic, tag)
    }

    pub fn vault(name: &str) -> Self {
        Self::base(name, Kind::Vault, "")
    }

    pub fn system(mut self, writable: bool) -> Self {
        self.pinned = true;
        self.readonly = !writable;
        self
    }

    pub fn add(&mut self, node: Node) {
        self.children.push(node);
    }

    pub fn size(&self) -> usize {
        match self.kind {
            Kind::Dynamic => procfs::generate(self.tag).len(),
            _ => self.data.len(),
        }
    }
}

#[derive(Clone, Copy)]
pub enum Error {
    NotFound,
    NotDir,
    IsDir,
    Denied,
    Exists,
    Invalid,
}

impl Error {
    pub fn code(self) -> &'static str {
        match self {
            Error::NotFound => "ENOENT",
            Error::NotDir => "ENOTDIR",
            Error::IsDir => "EISDIR",
            Error::Denied => "EPERM",
            Error::Exists => "EEXIST",
            Error::Invalid => "EINVAL",
        }
    }
}

pub struct Entry {
    pub name: String,
    pub kind: &'static str,
    pub size: usize,
}

pub struct Stat {
    pub kind: &'static str,
    pub size: usize,
    pub entries: usize,
}

static mut ROOT: Option<Node> = None;

pub fn init() {
    let mut root = Node::dir("/");
    ramfs::populate(&mut root);
    devfs::populate(&mut root);
    procfs::populate(&mut root);
    vault_fs::populate(&mut root);
    unsafe { ROOT = Some(root) };
}

pub fn parts(path: &str) -> Vec<&str> {
    path.split('/').filter(|s| !s.is_empty() && *s != ".").collect()
}

pub fn normalize<'a>(cwd: &'a str, input: &'a str) -> String {
    let mut stack: Vec<&str> = if input.starts_with('/') { Vec::new() } else { parts(cwd) };
    for piece in input.split('/') {
        if piece.is_empty() || piece == "." {
            continue;
        }
        if piece == ".." {
            stack.pop();
            continue;
        }
        stack.push(piece);
    }
    let mut out = String::from("/");
    for (i, p) in stack.iter().enumerate() {
        if i > 0 {
            out.push('/');
        }
        out.push_str(p);
    }
    out
}

unsafe fn walk(names: &[&str]) -> Option<&'static mut Node> {
    let mut cur = (*addr_of_mut!(ROOT)).as_mut()?;
    for name in names {
        let idx = cur.children.iter().position(|c| c.name == *name)?;
        cur = &mut cur.children[idx];
    }
    Some(cur)
}

unsafe fn guard(names: &[&str], check_pin: bool) -> Result<(), Error> {
    let mut cur = (*addr_of_mut!(ROOT)).as_mut().ok_or(Error::NotFound)?;
    for (i, name) in names.iter().enumerate() {
        let idx = cur.children.iter().position(|c| c.name == *name).ok_or(Error::NotFound)?;
        cur = &mut cur.children[idx];
        if cur.readonly {
            return Err(Error::Denied);
        }
        if check_pin && i + 1 == names.len() && cur.pinned {
            return Err(Error::Denied);
        }
    }
    Ok(())
}

pub fn mounts() -> Vec<(String, bool)> {
    unsafe {
        match (*addr_of_mut!(ROOT)).as_ref() {
            Some(root) => root
                .children
                .iter()
                .filter(|c| c.pinned)
                .map(|c| (c.name.clone(), !c.readonly))
                .collect(),
            None => Vec::new(),
        }
    }
}

pub fn read(path: &str) -> Result<Vec<u8>, Error> {
    if vault_fs::blocked(path) {
        vault_fs::audit(path, "read");
        return Err(Error::Denied);
    }
    let names = parts(path);
    unsafe {
        let node = walk(&names).ok_or(Error::NotFound)?;
        match node.kind {
            Kind::Dir => Err(Error::IsDir),
            Kind::Vault => Err(Error::Denied),
            Kind::Dynamic => Ok(procfs::generate(node.tag)),
            Kind::Device => Ok(devfs::read(node.tag)),
            Kind::File => Ok(node.data.clone()),
        }
    }
}

pub fn write(path: &str, data: &[u8]) -> Result<usize, Error> {
    if vault_fs::blocked(path) {
        vault_fs::audit(path, "write");
        return Err(Error::Denied);
    }
    let names = parts(path);
    unsafe {
        guard(&names, true)?;
        let node = walk(&names).ok_or(Error::NotFound)?;
        match node.kind {
            Kind::Dir => Err(Error::IsDir),
            Kind::Vault => Err(Error::Denied),
            Kind::Dynamic => Err(Error::Denied),
            Kind::Device => Ok(devfs::write(node.tag, data)),
            Kind::File => {
                node.data = data.to_vec();
                Ok(data.len())
            }
        }
    }
}

pub fn list(path: &str) -> Result<Vec<Entry>, Error> {
    if vault_fs::blocked(path) {
        vault_fs::audit(path, "list");
        return Err(Error::Denied);
    }
    let names = parts(path);
    unsafe {
        let node = walk(&names).ok_or(Error::NotFound)?;
        if node.kind == Kind::Vault {
            return Err(Error::Denied);
        }
        if node.kind != Kind::Dir {
            return Err(Error::NotDir);
        }
        Ok(node
            .children
            .iter()
            .map(|c| Entry { name: c.name.clone(), kind: c.kind.label(), size: c.size() })
            .collect())
    }
}

pub fn make(path: &str, dir: bool) -> Result<(), Error> {
    if vault_fs::blocked(path) {
        vault_fs::audit(path, "create");
        return Err(Error::Denied);
    }
    let names = parts(path);
    let (last, parents) = names.split_last().ok_or(Error::Invalid)?;
    if parents.is_empty() {
        return Err(Error::Denied);
    }
    unsafe {
        guard(parents, false)?;
        let parent = walk(parents).ok_or(Error::NotFound)?;
        if parent.kind != Kind::Dir {
            return Err(Error::NotDir);
        }
        if parent.children.iter().any(|c| c.name == *last) {
            return Err(Error::Exists);
        }
        let node = if dir { Node::dir(*last) } else { Node::file(*last, b"") };
        parent.children.push(node);
    }
    Ok(())
}

pub fn remove(path: &str) -> Result<(), Error> {
    if vault_fs::blocked(path) {
        vault_fs::audit(path, "remove");
        return Err(Error::Denied);
    }
    let names = parts(path);
    let (last, parents) = names.split_last().ok_or(Error::Invalid)?;
    unsafe {
        guard(&names, true)?;
        let parent = walk(parents).ok_or(Error::NotFound)?;
        let idx = parent.children.iter().position(|c| c.name == *last).ok_or(Error::NotFound)?;
        let kind = parent.children[idx].kind;
        if kind != Kind::File && kind != Kind::Dir {
            return Err(Error::Denied);
        }
        parent.children.remove(idx);
    }
    Ok(())
}

pub fn stat(path: &str) -> Result<Stat, Error> {
    if vault_fs::blocked(path) {
        vault_fs::audit(path, "stat");
        return Err(Error::Denied);
    }
    let names = parts(path);
    unsafe {
        let node = walk(&names).ok_or(Error::NotFound)?;
        Ok(Stat { kind: node.kind.label(), size: node.size(), entries: node.children.len() })
    }
}
