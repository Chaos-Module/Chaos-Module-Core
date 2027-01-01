// SPDX-License-Identifier: Apache-2.0
//! Signed, resource-free detached deployments. One worker owns all state.
//! The UI only sees a copy of the selected version and routes.
use super::{
    signature::{self, Identity, Release},
    update_state::{Bank, State, BYTES},
    *,
};
use crate::platform::p67_storage::File;
use core::sync::atomic::AtomicU32;

pub(super) struct Paths {
    pub journal: &'static [u8],
    pub journal_stage: &'static [u8],
    pub a_cube: &'static [u8],
    pub a_image: &'static [u8],
    pub b_cube: &'static [u8],
    pub b_image: &'static [u8],
}

fn paths(bank: Bank) -> Option<(&'static [u8], &'static [u8])> {
    match bank {
        Bank::A => Some((UPDATE_PATHS.a_cube, UPDATE_PATHS.a_image)),
        Bank::B => Some((UPDATE_PATHS.b_cube, UPDATE_PATHS.b_image)),
        _ => None,
    }
}

static GENERATION: AtomicU32 = AtomicU32::new(0);
static DISPLAY: [AtomicU8; 33] = [const { AtomicU8::new(0) }; 33];

pub(super) fn revision() -> u32 {
    GENERATION.load(Ordering::SeqCst)
}

pub(super) fn display() -> Option<[u8; 33]> {
    // Never spin on the UI thread if the worker was preempted mid-publication.
    let generation = revision();
    if generation & 1 != 0 || generation == 0 {
        return None;
    }
    let data = core::array::from_fn(|i| DISPLAY[i].load(Ordering::SeqCst));
    (revision() == generation).then_some(data)
}

fn publish(release: Option<Release>, restart: bool) {
    let mut view = [0; 33];
    if let Some(r) = release {
        view[..16].copy_from_slice(&r.version);
        view[16..32].copy_from_slice(&r.pages);
    }
    view[32] = restart as u8;
    if display() == Some(view) {
        return;
    }
    GENERATION.fetch_add(1, Ordering::SeqCst);
    for (dest, value) in DISPLAY.iter().zip(view) {
        dest.store(value, Ordering::SeqCst);
    }
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

fn read_journal(path: &[u8]) -> Result<Option<[u8; BYTES]>, IntakeError> {
    let fd = open(path, READ);
    if fd < 0 {
        return if missing_file(fd) {
            Ok(None)
        } else {
            Err(IntakeError::Io)
        };
    }
    let mut buf = [0; BYTES + 1];
    let mut used = 0;
    let result = loop {
        let rest = &mut buf[used..];
        let n = unsafe { platform::fs_read(fd, rest.as_mut_ptr().cast(), rest.len() as u32) };
        if n < 0 || n as usize > rest.len() {
            break Err(IntakeError::Io);
        }
        if n == 0 {
            break if used == BYTES {
                Ok(Some(buf[..BYTES].try_into().unwrap()))
            } else {
                Err(IntakeError::Rejected)
            };
        }
        used += n as usize;
        if used > BYTES {
            break Err(IntakeError::Rejected);
        }
    };
    close(fd).and(result)
}

fn persist(state: State) -> bool {
    let bytes = state.encode();
    let Ok(fd) = create_stage(UPDATE_PATHS.journal_stage) else {
        return false;
    };
    let output = File(fd);
    if !unsafe { io::fs_write_all(fd, &bytes) } || output.sync_close().is_err() {
        return false;
    }
    matches!(read_journal(UPDATE_PATHS.journal_stage), Ok(Some(check)) if check==bytes)
        && rename_path(UPDATE_PATHS.journal_stage, UPDATE_PATHS.journal)
}

fn inspect(input: i32, output: Option<i32>) -> Result<Release, IntakeError> {
    use signature::Error;
    let result = signature::inspect(&UPDATE_POLICY, cube_runtime::HOST_SIZE, |buf| {
        let n = unsafe { platform::fs_read(input, buf.as_mut_ptr().cast(), buf.len() as u32) };
        if n < 0 || n as usize > buf.len() {
            return Err(Error::Io);
        }
        let n = n as usize;
        if n > 0 && output.is_some_and(|fd| !unsafe { io::fs_write_all(fd, &buf[..n]) }) {
            return Err(Error::Io);
        }
        Ok(n)
    })
    .map_err(|e| match e {
        Error::Io => IntakeError::Io,
        Error::Invalid => IntakeError::Rejected,
        Error::HostTooOld => IntakeError::HostTooOld,
    });
    close(input).and(result)
}

fn image(r: Release) -> Artifact {
    Artifact {
        size: r.module_size,
        digest: r.module_hash,
    }
}

fn archive(r: Release) -> Artifact {
    Artifact {
        size: r.size,
        digest: r.identity.hash,
    }
}

fn receive(p: &ApprovedPackage, input: i32) -> Result<Release, IntakeError> {
    let staged = match create_stage(p.stage) {
        Ok(fd) => File(fd),
        Err(e) => {
            let _ = close(input);
            return Err(e);
        }
    };
    let r = inspect(input, Some(staged.0))?;
    staged.sync_close().map_err(|_| IntakeError::Io)?;
    Ok(r)
}

fn unpack(p: &ApprovedPackage, r: Release, bank: Bank) -> Result<(), IntakeError> {
    let (cube, module) = paths(bank).ok_or(IntakeError::Rejected)?;
    let staged = File(create_stage(p.module_stage)?);
    let span = CopySpan {
        fd: staged.0,
        start: r.module_offset,
        end: r.module_offset + r.module_size,
    };
    // Re-read the staged archive, not the sender's descriptor, then re-read
    // the native file after sync. Neither path is live before the journal swap.
    verify_file(p.stage, &archive(r), Some(span)).map_err(|_| IntakeError::Io)?;
    staged.sync_close().map_err(|_| IntakeError::Io)?;
    verify_file(p.module_stage, &image(r), None).map_err(|_| IntakeError::Io)?;
    if rename_path(p.module_stage, module) && rename_path(p.stage, cube) {
        Ok(())
    } else {
        Err(IntakeError::Io)
    }
}

pub(super) struct Update {
    state: State,
    // The cache is only a verified descriptor. Recheck both hashes on enable.
    cached: Option<Release>,
    resident: Option<Identity>,
}

impl Update {
    pub fn new(p: &ApprovedPackage) -> Self {
        Self {
            state: State::new(
                false,
                Identity {
                    code: UPDATE_POLICY.baseline,
                    hash: p.archive.digest,
                },
            ),
            cached: None,
            resident: None,
        }
    }

    fn store(&mut self, state: State) -> bool {
        if state == self.state {
            return true;
        }
        if !persist(state) {
            return false;
        }
        self.state = state;
        true
    }

    pub fn waiting_restart(&self) -> bool {
        self.state.waiting != Bank::Empty && self.resident.is_some_and(|id| id != self.state.next)
    }

    fn selected(&self) -> (Bank, Identity) {
        if self.state.waiting != Bank::Empty && !self.waiting_restart() {
            (self.state.waiting, self.state.next)
        } else {
            (self.state.live, self.state.floor)
        }
    }

    fn show(&self) {
        let id = self.selected().1;
        publish(
            self.cached.filter(|r| r.identity == id),
            self.waiting_restart(),
        );
    }

    fn check(&mut self, p: &ApprovedPackage) -> Result<&'static [u8], IntakeError> {
        let (bank, id) = self.selected();
        if bank == Bank::Legacy {
            if UPDATE_POLICY.baseline == 0 {
                return Err(IntakeError::Rejected);
            }
            verify_file(p.published, &p.archive, None)?;
            verify_file(p.module_path, &p.module, None)?;
            self.cached = None;
            return Ok(p.module_path);
        }
        let (cube, module) = paths(bank).ok_or(IntakeError::Missing)?;
        let release = if let Some(r) = self.cached.filter(|r| r.identity == id) {
            verify_file(cube, &archive(r), None)?;
            r
        } else {
            let fd = open(cube, READ);
            if fd < 0 {
                return Err(if missing_file(fd) {
                    IntakeError::Missing
                } else {
                    IntakeError::Io
                });
            }
            let r = inspect(fd, None)?;
            if r.identity != id {
                return Err(IntakeError::Rejected);
            }
            r
        };
        verify_file(module, &image(release), None)?;
        self.cached = Some(release);
        Ok(module)
    }

    fn rollback(&mut self, p: &ApprovedPackage) -> bool {
        if !self.store(self.state.rollback()) {
            return false;
        }
        self.cached = None;
        publish_status(p.status_stage, p.status, b"rolled_back\n");
        self.show();
        true
    }

    pub fn restore(
        &mut self,
        p: &ApprovedPackage,
        legacy: bool,
        auto: bool,
    ) -> Result<bool, IntakeError> {
        let base = Identity {
            code: UPDATE_POLICY.baseline,
            hash: p.archive.digest,
        };
        self.state = match read_journal(UPDATE_PATHS.journal)? {
            Some(bytes) => State::decode(&bytes, base).ok_or(IntakeError::Rejected)?,
            None => State::new(legacy, base),
        };
        if self.state.trying && !self.rollback(p) {
            return Err(IntakeError::Io);
        }
        if self.selected().0 == Bank::Empty {
            return Ok(false);
        }
        // An opted-out deployment still shows the authenticated version.
        // Running deployments perform this check immediately in load().
        if !auto {
            match self.checked_selection(p) {
                Ok(_) => self.show(),
                Err(IntakeError::Io) => return Err(IntakeError::Io),
                Err(_) => return Ok(false),
            }
        }
        Ok(true)
    }

    fn checked_selection(&mut self, p: &ApprovedPackage) -> Result<&'static [u8], IntakeError> {
        match self.check(p) {
            Err(IntakeError::Io) => Err(IntakeError::Io),
            Err(_) if self.state.waiting != Bank::Empty && !self.waiting_restart() => {
                if !self.rollback(p) {
                    return Err(IntakeError::Io);
                }
                self.check(p)
            }
            other => other,
        }
    }

    pub fn deliver(
        &mut self,
        p: &ApprovedPackage,
        input: i32,
    ) -> Result<&'static [u8], IntakeError> {
        let result = receive(p, input).and_then(|release| {
            let (state, bank) = self
                .state
                .offer(release.identity)
                .ok_or(IntakeError::Superseded)?;
            let (cube, module) = paths(bank).ok_or(IntakeError::Rejected)?;
            // A duplicate repairs damaged files without re-registering code.
            if state != self.state
                || verify_file(cube, &archive(release), None).is_err()
                || verify_file(module, &image(release), None).is_err()
            {
                unpack(p, release, bank)?;
                if !self.store(state) {
                    return Err(IntakeError::Io);
                }
            }
            if !self.waiting_restart() {
                self.cached = Some(release);
            }
            self.show();
            Ok(if self.waiting_restart() {
                b"restart_required\n".as_slice()
            } else {
                b"verified\n"
            })
        });
        unlink_if_present(p.stage);
        unlink_if_present(p.module_stage);
        result
    }

    pub fn load(
        &mut self,
        p: &ApprovedPackage,
        registration: &mut Registration,
        deployed: &mut bool,
    ) -> Result<Resident, &'static [u8]> {
        if self.waiting_restart() && self.state.live == Bank::Empty {
            return Err(b"restart_required\n");
        }
        let module = match self.checked_selection(p) {
            Ok(path) => path,
            Err(IntakeError::Io) => return Err(b"io_error\n"),
            Err(_) => {
                *deployed = false;
                return Err(b"delivery_required\n");
            }
        };
        if !ensure_directory(p.settings_directory) {
            return Err(b"io_error\n");
        }
        let (bank, id) = self.selected();
        if self.resident.is_some_and(|loaded| loaded != id) {
            return Err(b"restart_required\n");
        }
        if bank == self.state.waiting {
            let trial = self.state.begin().ok_or(b"io_error\n".as_slice())?;
            if !self.store(trial) {
                return Err(b"io_error\n");
            }
        }
        if matches!(registration, Registration::NotLoaded) {
            #[cfg(not(chaos_lvgl8))]
            { *registration = load_verified(module, p.load_name, p.id); }
            #[cfg(chaos_lvgl8)]
            {
                let selected = self.cached.filter(|release| release.identity == id)
                    .ok_or(b"delivery_required\n".as_slice())?;
                *registration = platform::native_modules::load_cube(
                    module, p.id, selected.module_size, &selected.module_hash,
                );
            }
            if !matches!(registration, Registration::NotLoaded) {
                self.resident = Some(id);
            }
        }
        let resident = match *registration {
            Registration::Accepted(resident) => resident,
            Registration::Rejected => return Err(b"registration_failed\n"),
            Registration::NotLoaded => return Err(b"load_failed\n"),
        };
        let Some(pages) = resident.pages else {
            return Err(b"registration_failed\n");
        };
        if resident.resource_sampler
            || pages.directory
            || self
                .cached
                .is_some_and(|r| r.pages.iter().any(|&n| n != 0 && n as u32 >= pages.count))
        {
            return Err(b"registration_failed\n");
        }
        self.show();
        Ok(resident)
    }

    pub fn trying(&self) -> bool {
        self.state.trying
    }

    pub fn finish(&mut self, p: &ApprovedPackage, success: bool) -> bool {
        if !self.state.trying {
            return true;
        }
        if !success {
            return self.rollback(p);
        }
        let Some(confirmed) = self.state.confirm() else {
            return false;
        };
        if !self.store(confirmed) {
            return false;
        }
        // Keep the other bank intact until the next delivery. A legacy install
        // can no longer be selected after this point.
        unlink_if_present(p.published);
        unlink_if_present(p.module_path);
        publish_status(p.status_stage, p.status, b"verified\n");
        self.show();
        true
    }

    pub fn has_live(&self) -> bool {
        self.state.live != Bank::Empty
    }

    pub fn remove(&mut self) -> bool {
        if !self.store(self.state.removed()) {
            return false;
        }
        self.cached = None;
        publish(None, false);
        let mut ok = true;
        for path in [
            UPDATE_PATHS.journal_stage,
            UPDATE_PATHS.a_cube,
            UPDATE_PATHS.a_image,
            UPDATE_PATHS.b_cube,
            UPDATE_PATHS.b_image,
        ] {
            ok &= unlink_if_present(path);
        }
        ok
    }
}
