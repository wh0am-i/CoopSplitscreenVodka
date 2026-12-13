// SPDX-License-Identifier: GPL-3.0-or-later

use serde_json::{Value, json};
use std::{fs::{self, File, OpenOptions}, io, os::windows::fs::{MetadataExt, OpenOptionsExt}, path::{Path, PathBuf}};

const TITLE: &str = "7952987A";
const APPEARANCES: u32 = 2;
const MAX_AMMO: u32 = 999;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct P2Profile {
    pub money: u32,
    pub appearance: u32,
    pub weapons: u32,
    pub selected: u32,
    pub ammo: [u32; 2],
}

impl Default for P2Profile {
    fn default() -> Self { Self { money: 0, appearance: 0, weapons: 1, selected: 0, ammo: [36, 0] } }
}

impl P2Profile {
    fn valid(self) -> bool {
        self.money <= i32::MAX as u32 && self.appearance < APPEARANCES
            && self.weapons <= 3 && self.selected < 2
            && self.ammo.iter().all(|&amount| amount <= MAX_AMMO)
    }

    fn decode(data: &Value) -> io::Result<Self> {
        let scalar = |value: &Value| value.as_u64().and_then(|n| u32::try_from(n).ok());
        let read = || Some(Self {
            money: scalar(&data["money"])?,
            appearance: scalar(&data["appearance"])?,
            weapons: scalar(&data["weapons"])?,
            selected: scalar(&data["selected"])?,
            ammo: [scalar(&data["ammo"][0])?, scalar(&data["ammo"][1])?],
        });
        read().filter(|state| data["version"] == 1 && state.valid())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid P2 profile"))
    }
}

const _: () = assert!(size_of::<P2Profile>() == 24);

#[derive(Debug, PartialEq, Eq)]
pub struct StorySlot {
    pub number: u16,
    provider: PathBuf,
    container: String,
    revision: u64,
}

fn directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir() && meta.file_attributes() & 0x400 == 0)
}

fn directories(root: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    fs::read_dir(root).into_iter().flatten().filter_map(Result::ok)
        .map(|entry| entry.path()).filter(|path| directory(path))
}

fn slot_number(name: &str) -> Option<u16> {
    let (name, hash) = name.split_once('~')?;
    let digits = name.strip_prefix("SARC")?;
    if hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        || digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) { return None; }
    digits.parse().ok()
}

fn revision(container: &Path) -> Option<u64> {
    directories(container).filter_map(|version| {
        let suffix = version.file_name()?.to_str()?.strip_prefix('v')?;
        let number = suffix.parse::<u64>().ok()?;
        (number != 0 && suffix == number.to_string() && version.join("manifest").is_file()
            && version.join("0").is_file()).then_some(number)
    }).max()
}

pub fn story_slots(data: &Path) -> Vec<StorySlot> {
    let root = data.join(TITLE).join("saves");
    let mut slots = Vec::new();
    for provider in directories(&root).flat_map(|user| directories(&user)) {
        let Ok(relative_provider) = provider.strip_prefix(&root) else { continue; };
        for path in directories(&provider) {
            let Some(container) = path.file_name().and_then(|name| name.to_str()) else { continue; };
            let Some(number) = slot_number(container) else { continue; };
            if let Some(revision) = revision(&path) {
                slots.push(StorySlot {
                    number, provider: relative_provider.to_path_buf(), container: container.to_owned(), revision,
                });
            }
        }
    }
    slots.sort_unstable_by_key(|slot| slot.number);
    let duplicates: Vec<_> = slots.windows(2)
        .filter_map(|pair| (pair[0].number == pair[1].number).then_some(pair[0].number)).collect();
    slots.retain(|slot| !duplicates.contains(&slot.number));
    slots
}

static ACTIVE: std::sync::Mutex<Option<ProfileSession>> = std::sync::Mutex::new(None);

pub(crate) fn begin(slot: u16) -> io::Result<P2Profile> {
    let mut active = ACTIVE.lock().map_err(|_| io::Error::other("P2 profile lock unavailable"))?;
    let data = std::env::var_os("LARP_DATA_DIR").map(PathBuf::from)
        .filter(|path| path.is_absolute()).ok_or(io::ErrorKind::NotFound)?;
    let session = ProfileSession::open(&data, slot)?;
    let state = session.state();
    *active = Some(session);
    Ok(state)
}

pub(crate) fn persist(state: P2Profile, close: bool) -> io::Result<()> {
    let mut active = ACTIVE.lock().map_err(|_| io::Error::other("P2 profile lock unavailable"))?;
    let result = active.as_mut().ok_or(io::ErrorKind::NotFound)?.save(state);
    if close && result.is_ok() { active.take(); }
    result
}

pub(crate) fn abandon() {
    if let Ok(mut active) = ACTIVE.lock() { active.take(); }
}

pub(crate) struct ProfileSession {
    state: P2Profile,
    persistence: Option<Checkpoint>,
}

struct Checkpoint {
    root: PathBuf,
    story: PathBuf,
    revision: u64,
    needs_initial_snapshot: bool,
    _lock: File,
}

impl Checkpoint {
    fn path(root: &Path, revision: u64) -> PathBuf {
        root.join(format!("p2-v{revision}.local.json"))
    }

    fn write(&mut self, state: P2Profile) -> io::Result<()> {
        let Some(revision) = revision(&self.story) else { return Ok(()); };
        if revision < self.revision || (revision == self.revision && !self.needs_initial_snapshot) {
            return Ok(());
        }
        let path = Self::path(&self.root, revision);
        let tmp = path.with_extension("writing.local");
        let mut file = File::create(&tmp)?;
        serde_json::to_writer(&mut file, &json!({
            "version": 1, "money": state.money, "appearance": state.appearance,
            "weapons": state.weapons, "selected": state.selected, "ammo": state.ammo
        })).map_err(io::Error::other)?;
        file.sync_all()?;
        drop(file);
        fs::rename(tmp, path)?;
        self.revision = revision;
        self.needs_initial_snapshot = false;
        Ok(())
    }
}

impl ProfileSession {
    pub(crate) fn open(data: &Path, slot_token: u16) -> io::Result<Self> {
        if slot_token == 0 {
            return Ok(Self { state: P2Profile::default(), persistence: None });
        }
        let slot = story_slots(data).into_iter().find(|slot| slot.number + 1 == slot_token)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Story slot unavailable"))?;
        let title = data.join(TITLE);
        let story = title.join("saves").join(&slot.provider).join(&slot.container);
        let root = title.join("CoopSplitscreenVodka").join(slot.provider).join(slot.container);
        fs::create_dir_all(&root)?;
        let lock = OpenOptions::new().write(true).create(true).truncate(false).share_mode(0)
            .open(root.join("p2.local.lock"))?;
        let path = Checkpoint::path(&root, slot.revision);
        let (state, needs_initial_snapshot) = match fs::read(&path) {
            Ok(bytes) => {
                let value = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
                (P2Profile::decode(&value)?, false)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => (P2Profile::default(), true),
            Err(error) => return Err(error),
        };
        Ok(Self {
            state, persistence: Some(Checkpoint {
                root, story, revision: slot.revision, needs_initial_snapshot, _lock: lock,
            }),
        })
    }

    pub(crate) fn state(&self) -> P2Profile { self.state }

    pub(crate) fn save(&mut self, state: P2Profile) -> io::Result<()> {
        if !state.valid() { return Err(io::ErrorKind::InvalidData.into()); }
        if let Some(checkpoint) = &mut self.persistence { checkpoint.write(state)?; }
        self.state = state;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(slot: &Path, version: &str) {
        let directory = slot.join(version);
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("manifest"), b"fixture").unwrap();
        fs::write(directory.join("0"), b"story").unwrap();
    }

    #[test]
    fn p2_checkpoints_follow_the_selected_committed_story_revision() {
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
        let root = std::env::temp_dir().join(format!("coop-profiles-{}-{}", std::process::id(), time.as_nanos()));
        let provider = root.join(TITLE).join("saves").join("local-user").join("local-game");
        let slot = provider.join("SARC0000~0123456789abcdef");
        let other = provider.join("SARC0001~1123456789abcdef");
        commit(&slot, "v1");
        commit(&slot, "v2.new");
        commit(&other, "v1");
        let first = P2Profile { money: 125, appearance: 1, weapons: 3, selected: 1, ammo: [3, 11] };
        let later = P2Profile { money: 175, ..first };
        let mut session = ProfileSession::open(&root, 1).unwrap();
        assert!(ProfileSession::open(&root, 1).is_err());
        session.save(first).unwrap();
        session.save(later).unwrap();
        drop(session);
        let mut session = ProfileSession::open(&root, 1).unwrap();
        assert_eq!(session.state(), first);
        assert_eq!(ProfileSession::open(&root, 2).unwrap().state(), P2Profile::default());
        commit(&slot, "v2");
        session.save(later).unwrap();
        drop(session);
        assert_eq!(ProfileSession::open(&root, 1).unwrap().state(), later);
        assert_eq!(fs::read(slot.join("v2/0")).unwrap(), b"story");
        fs::remove_dir_all(root).unwrap();
    }
}
