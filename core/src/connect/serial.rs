//! One authenticated byte stream owned by the ChaosConnect task.

use super::{Authorization, Mailboxes, Module, Session, IDLE_MS};

const HELLO_MS: u64 = 10_000;
const REPLY_MS: u64 = 5_000;
const READS_PER_POLL: usize = 8;

pub(crate) trait Serial {
    /// `Ok(0)` means try again later. EOF and fatal I/O return `Err(())`.
    fn read(&mut self, output: &mut [u8]) -> Result<usize, ()>;
    /// The adapter may accept a prefix. It must consume or copy it before returning.
    fn write(&mut self, bytes: &[u8]) -> Result<usize, ()>;
}

pub(crate) struct Carrier<'a, F: Mailboxes> {
    session: Session<'a, F>,
    hello_deadline: u64,
    reply_deadline: u64,
    reply_size: usize,
    sent: usize,
    attached: bool,
}

impl<'a, F: Mailboxes> Carrier<'a, F> {
    pub(crate) const fn new(files: F, modules: &'a dyn Fn(usize) -> Option<Module>) -> Self {
        Self {
            session: Session::new(files, modules, 1),
            hello_deadline: 0,
            reply_deadline: 0,
            reply_size: 0,
            sent: 0,
            attached: false,
        }
    }

    /// Attach only after the transport reports an authenticated connection.
    /// The epoch must be unique for the lifetime of the device process.
    pub(crate) fn attach(&mut self, epoch: u32, now_ms: u64) {
        assert_ne!(epoch, 0);
        self.disconnect();
        let state = &mut self.session.state;
        state.epoch = epoch;
        state.prefix = None;
        state.approval_deadline = 0;
        state.idle_deadline = 0;
        state.closed = false;
        self.hello_deadline = now_ms.saturating_add(HELLO_MS);
        self.attached = true;
    }

    pub(crate) fn pending_approval(&mut self, now_ms: u64) -> Option<u32> {
        self.session.pending_approval(now_ms)
    }

    pub(crate) fn decide(&mut self, epoch: u32, permit_upload: Option<bool>, now_ms: u64) -> bool {
        self.session.decide(epoch, permit_upload, now_ms)
    }

    pub(crate) fn set_grants(&mut self, epoch: u32, choices: Option<u8>, now: u64) -> bool {
        self.attached && self.session.set_grants(epoch, choices, now)
    }

    pub(crate) fn decide_media(&mut self, epoch: u32, now_ms: u64) -> bool {
        self.session.decide_media(epoch, now_ms)
    }

    #[cfg(chaos_application_service)]
    pub(crate) fn cube_progress(&self) -> Option<u32> {
        self.session.cube_progress()
    }

    pub(crate) fn authorized(&self) -> bool {
        self.attached && self.session.state.auth == Authorization::Allowed
    }

    /// Run on the owner task with a monotonic clock. Returning false releases
    /// all session resources and tells the carrier to close the connection.
    pub(crate) fn poll(&mut self, link: &mut impl Serial, now_ms: u64) -> bool {
        if self.poll_attached(link, now_ms).is_err() {
            self.disconnect();
            return false;
        }
        true
    }

    fn poll_attached(&mut self, link: &mut impl Serial, now_ms: u64) -> Result<(), ()> {
        if !self.attached {
            return Err(());
        }
        let state = &mut self.session.state;
        let already_closed = state.closed;
        state.expire(now_ms);
        if state.closed && !already_closed {
            return Err(());
        }
        let deadline = match state.auth {
            Authorization::NoRequest if state.closed => self.reply_deadline,
            Authorization::NoRequest => self.hello_deadline,
            Authorization::Pending | Authorization::Denied | Authorization::Expired => {
                state.approval_deadline.saturating_add(IDLE_MS)
            }
            Authorization::Allowed => u64::MAX,
        };
        if now_ms >= deadline || (state.closed && self.sent == self.reply_size) {
            return Err(());
        }

        if self.sent < self.reply_size {
            if now_ms >= self.reply_deadline {
                return Err(());
            }
            let queued = &self.session.response[self.sent..self.reply_size];
            let sent = link.write(queued)?;
            if sent > queued.len() {
                return Err(());
            }
            self.sent += sent;
            if self.sent != self.reply_size {
                return Ok(());
            }
            if state.closed {
                return Err(());
            }
        }

        let mut input = [0; 512];
        let session = &mut self.session;
        for _ in 0..READS_PER_POLL {
            // A short receive window stops at a frame boundary. A second
            // request waits in the stream until the previous reply is flushed.
            let limit = session.stream.remaining().min(input.len());
            let count = link.read(&mut input[..limit])?;
            if count == 0 {
                break;
            }
            if count > limit {
                return Err(());
            }
            let mut reply = None;
            if !session.stream.feed(&input[..count], |packet| {
                reply = session.state.reply(
                    packet,
                    now_ms,
                    &mut session.payload,
                    &mut session.response,
                );
            }) {
                return Err(());
            }
            if let Some(size) = reply {
                // Flush immediately while the stream is writable. Preserve the
                // suffix on short writes, never read over an unsent response.
                self.reply_size = size;
                self.reply_deadline = now_ms.saturating_add(REPLY_MS);
                self.sent = link.write(&session.response[..size])?;
                if self.sent > size || (self.sent == size && session.state.closed) {
                    return Err(());
                }
                break;
            }
        }
        Ok(())
    }

    pub(crate) fn disconnect(&mut self) {
        self.attached = false;
        self.reply_size = 0;
        self.sent = 0;
        self.session.disconnect();
    }
}
