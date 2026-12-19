//! A user-requested Classic Bluetooth visibility window, owned by the SPP task.
//! Pairing, encryption and peer authorization remain separate operations.

const CONNECTABLE: u8 = 1;
const VISIBLE: u8 = 2;
const WINDOW_MS: u64 = 60_000;
const CHECK_MS: u64 = 1_000;

pub(crate) enum Window {
    Idle,
    Active {
        owned: bool,
        opened: u64,
        checked: u64,
        last: u64,
    },
    Restoring(Option<u64>),
}

impl Window {
    /// A true return means the user's original window is still open. Polling
    /// never extends it. A failed close retains ownership for a later retry.
    pub(crate) fn update(
        &mut self,
        requested: bool,
        now: Option<u64>,
        mut get: impl FnMut() -> u8,
        mut set: impl FnMut(u8) -> bool,
    ) -> Result<bool, ()> {
        match *self {
            Self::Idle => {
                if !requested {
                    return Ok(false);
                }
                let now = now.ok_or(())?;
                let owned = match get() {
                    CONNECTABLE => {
                        // IPC may have committed even if its reply was lost.
                        if !set(VISIBLE) || get() != VISIBLE {
                            *self = Self::Restoring(None);
                            self.restore(Some(now), get, set)?;
                            return Err(());
                        }
                        true
                    }
                    VISIBLE => false,
                    // Zero also denotes an IPC failure. Never enable a radio
                    // where the previous mode could not be determined.
                    _ => return Err(()),
                };
                *self = Self::Active {
                    owned,
                    opened: now,
                    checked: now,
                    last: now,
                };
                return Ok(true);
            }
            Self::Restoring(Some(last))
                if now.is_some_and(|n| n >= last && n - last < CHECK_MS) =>
            {
                return Err(());
            }
            Self::Restoring(_) => {}
            Self::Active {
                owned,
                opened,
                checked,
                ref mut last,
            } => {
                if let Some(n) = now.filter(|&n| requested && n >= *last && n - opened < WINDOW_MS)
                {
                    *last = n;
                    if n - checked < CHECK_MS {
                        return Ok(true);
                    }
                    match get() {
                        VISIBLE => {
                            *self = Self::Active {
                                owned,
                                opened,
                                checked: n,
                                last: n,
                            };
                            return Ok(true);
                        }
                        CONNECTABLE => {
                            // The system closed the window. Do not reopen it.
                            *self = Self::Idle;
                            return Ok(false);
                        }
                        _ => {
                            *self = if owned {
                                Self::Restoring(now)
                            } else {
                                Self::Idle
                            };
                            return Err(());
                        }
                    }
                }
                if !owned {
                    *self = Self::Idle;
                    return Ok(false);
                }
            }
        }
        self.restore(now, get, set)?;
        Ok(false)
    }

    fn restore(
        &mut self,
        now: Option<u64>,
        mut get: impl FnMut() -> u8,
        mut set: impl FnMut(u8) -> bool,
    ) -> Result<(), ()> {
        *self = Self::Restoring(now);
        match get() {
            CONNECTABLE => (),
            VISIBLE if set(CONNECTABLE) && get() == CONNECTABLE => (),
            _ => return Err(()),
        }
        *self = Self::Idle;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    fn tick(w: &mut Window, mode: &Cell<u8>, request: bool, time: Option<u64>) -> Result<bool, ()> {
        w.update(
            request,
            time,
            || mode.get(),
            |n| {
                mode.set(n);
                true
            },
        )
    }

    #[test]
    fn idle_never_polls_the_adapter_and_users_own_a_bounded_window() {
        let mut w = Window::Idle;
        assert_eq!(w.update(false, None, || panic!(), |_| panic!()), Ok(false));
        let mode = Cell::new(CONNECTABLE);
        assert_eq!(tick(&mut w, &mode, true, Some(500)), Ok(true));
        assert_eq!(mode.get(), VISIBLE);
        assert_eq!(
            w.update(true, Some(501), || panic!(), |_| panic!()),
            Ok(true)
        );
        assert_eq!(tick(&mut w, &mode, true, Some(60499)), Ok(true));
        assert_eq!(tick(&mut w, &mode, true, Some(60500)), Ok(false));
        assert_eq!(mode.get(), CONNECTABLE);
    }

    #[test]
    fn cancel_connect_and_broken_clock_restore_only_our_own_change() {
        for (requested, time) in [(false, Some(150)), (true, None), (true, Some(90))] {
            for before in [CONNECTABLE, VISIBLE] {
                let mode = Cell::new(before);
                let mut w = Window::Idle;
                assert_eq!(tick(&mut w, &mode, true, Some(100)), Ok(true));
                assert_eq!(tick(&mut w, &mode, requested, time), Ok(false));
                assert_eq!(mode.get(), before);
            }
        }
    }

    #[test]
    fn unknown_scan_modes_and_external_cancellation_never_trigger_writes() {
        let mut w = Window::Idle;
        for mode in [0, 3, 255] {
            assert_eq!(w.update(true, Some(0), || mode, |_| panic!()), Err(()));
        }
        let mode = Cell::new(CONNECTABLE);
        assert_eq!(tick(&mut w, &mode, true, Some(100)), Ok(true));
        assert_eq!(
            w.update(true, Some(1101), || CONNECTABLE, |_| panic!()),
            Ok(false)
        );
    }

    #[test]
    fn failed_restore_retains_ownership_and_retries_without_busy_polling() {
        let mode = Cell::new(CONNECTABLE);
        let mut w = Window::Idle;
        assert_eq!(tick(&mut w, &mode, true, Some(100)), Ok(true));
        assert_eq!(
            w.update(false, Some(150), || mode.get(), |_| false),
            Err(())
        );
        assert_eq!(
            w.update(false, Some(151), || panic!(), |_| panic!()),
            Err(())
        );
        assert_eq!(tick(&mut w, &mode, false, Some(1200)), Ok(false));
        assert_eq!(mode.get(), CONNECTABLE);
    }
}
